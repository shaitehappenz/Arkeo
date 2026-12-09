"""Test the backup-bundle migration importer.

Builds two fake per-PC migration bundles (each = arkeo.db + pdfs/ + manifest.json),
imports them into a fresh central store, and asserts the records land correctly,
that a PDF scanned on two PCs is stored once and linked to both, and that
re-importing changes nothing (idempotent).
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib         # noqa: E402
import server          # noqa: E402
import migrate_import  # noqa: E402

PASS = FAIL = 0


def check(label, cond, detail=""):
    global PASS, FAIL
    if cond:
        PASS += 1; print(f"  PASS  {label}")
    else:
        FAIL += 1; print(f"  FAIL  {label}  {detail}")


SCHEMA = r"""
CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL, role TEXT NOT NULL, is_active INTEGER NOT NULL DEFAULT 1,
  force_pw_change INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE documents (id INTEGER PRIMARY KEY AUTOINCREMENT, file_path TEXT NOT NULL,
  document_type TEXT NOT NULL, sender TEXT NOT NULL, office TEXT NOT NULL DEFAULT '',
  date_received TEXT NOT NULL, scanned_by INTEGER NOT NULL, scanned_at TEXT NOT NULL,
  status TEXT NOT NULL, page_count INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  archived_at TEXT, remarks TEXT, updated_at TEXT NOT NULL, owner_email TEXT);
CREATE TABLE offices (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
  is_active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL);
CREATE TABLE budgets (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT,
  initial_amount INTEGER NOT NULL DEFAULT 0, created_by INTEGER NOT NULL, created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL);
"""


def make_bundle(root, instance, docs):
    """docs = list of (document_type, pdf_bytes). Builds a bundle folder."""
    bdir = os.path.join(root, f"migration-{instance}-20261204")
    pdfs = os.path.join(bdir, "pdfs")
    os.makedirs(pdfs, exist_ok=True)
    db = os.path.join(bdir, "arkeo.db")
    c = sqlite3.connect(db)
    c.executescript(SCHEMA)
    now = synclib.now_iso()
    c.execute("INSERT INTO users (username,password_hash,role,created_at) VALUES (?,?,?,?)",
              (f"officer_{instance}", "h", "Officer", now))
    c.execute("INSERT INTO offices (name,is_active,created_at) VALUES (?,1,?)", (f"Office {instance}", now))
    c.execute("INSERT INTO budgets (title,created_by,created_at,updated_at) VALUES (?,?,?,?)",
              (f"Fund {instance}", 1, now, now))
    for i, (dtype, pdf) in enumerate(docs):
        fname = f"{instance}-{i}.pdf"
        with open(os.path.join(pdfs, fname), "wb") as fh:
            fh.write(pdf)
        c.execute("INSERT INTO documents (file_path,document_type,sender,date_received,scanned_by,"
                  "scanned_at,status,updated_at) VALUES (?,?,?,?,?,?,?,?)",
                  (fname, dtype, "X", "2026-10-21", 1, now, "Received", now))
    c.commit(); c.close()
    with open(os.path.join(bdir, "manifest.json"), "w", encoding="utf-8") as fh:
        json.dump({"instance_id": instance, "full": True}, fh)
    return bdir


def main():
    work = tempfile.mkdtemp(prefix="arkeo_migrate_")
    central_db = os.path.join(work, "central", "central.db")
    blob_dir = os.path.join(work, "central", "blobs")

    pdf_a = b"%PDF shared " + b"A" * 500
    pdf_b = b"%PDF only-b " + b"B" * 600
    h_a = hashlib.sha256(pdf_a).hexdigest()
    h_b = hashlib.sha256(pdf_b).hexdigest()

    # PC1 has docA; PC2 has the SAME docA (same bytes) plus a unique docB.
    b1 = make_bundle(work, "PC1", [("Memo-A", pdf_a)])
    b2 = make_bundle(work, "PC2", [("Memo-A", pdf_a), ("Memo-B", pdf_b)])

    srv = server.Server({"central_db_path": central_db, "blob_dir": blob_dir, "token": "x"})
    migrate_import.import_bundle(srv, b1)
    migrate_import.import_bundle(srv, b2)

    c = sqlite3.connect(central_db); c.row_factory = sqlite3.Row
    print("[migrate] importing two PC bundles")
    docrecs = c.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='documents'").fetchone()[0]
    check("3 document records centralized (PC1 docA, PC2 docA, PC2 docB)", docrecs == 3, f"got {docrecs}")
    blobs = c.execute("SELECT COUNT(*) FROM doc_manifest").fetchone()[0]
    check("shared PDF deduped -> 2 blobs total", blobs == 2, f"got {blobs}")
    idmap_a = c.execute("SELECT COUNT(*) FROM id_map WHERE logical_id=?", (h_a,)).fetchone()[0]
    check("docA linked to both PCs", idmap_a == 2, f"got {idmap_a}")
    check("docA blob present", srv.find_blob(h_a) is not None)
    check("docB blob present", srv.find_blob(h_b) is not None)
    users = c.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='users'").fetchone()[0]
    check("users centralized from both PCs", users == 2, f"got {users}")
    offices = c.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='offices'").fetchone()[0]
    check("offices centralized", offices == 2, f"got {offices}")
    budgets = c.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='budgets'").fetchone()[0]
    check("budgets centralized", budgets == 2, f"got {budgets}")

    # Idempotent re-import.
    before = c.execute("SELECT COUNT(*) FROM sync_records").fetchone()[0]
    migrate_import.import_bundle(srv, b1)
    migrate_import.import_bundle(srv, b2)
    after = c.execute("SELECT COUNT(*) FROM sync_records").fetchone()[0]
    check("re-import is idempotent (no new records)", after == before, f"{before} -> {after}")

    c.close()
    print(f"\n{'='*44}\nRESULT: {PASS} passed, {FAIL} failed\n{'='*44}")
    shutil.rmtree(work, ignore_errors=True)
    return 0 if FAIL == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
