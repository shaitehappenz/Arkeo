"""End-to-end acceptance harness for the Arkeo sync layer.

Pure stdlib. Builds three throwaway Arkeo app DBs (faithful to the real
documents/users/offices/settings schema at migration 7), drives real sync
cycles, and asserts every acceptance criterion:

  1. PROPAGATE   a scanned document on instance 1 reaches the central store.
  2. IDEMPOTENT  running a cycle twice creates no duplicate records/files/bytes.
  3. DEDUP       the same PDF scanned on two instances -> one logical id, one
                 file hash in the manifest, both instances linked in id_map.
  4. CONFLICT    a differing field on that shared document -> a conflict row
                 flagged for a human (never silently discarded).
  5. WRITEBACK   with write-back enabled, instance 2 receives instance 1's
                 unique document into its live DB, with the user remapped...
  6. LOOP-SAFE   ...and does NOT re-push that mirrored row back up as its own.
  7. SOFT-DELETE deleting a row locally soft-deletes it centrally (never a hard
                 delete), and it drops out of the live set.
  8. MANIFEST    doc_manifest is content-addressed with correct size/ext.
  9. BUNDLE      build_import_bundle produces a loadable snapshot that excludes
                 soft-deleted docs, keeps live ones, and carries conflicts.

Run:
  python test_sync.py          (exit 0 = all passed, 1 = a failure)
"""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib          # noqa: E402
import sync_daemon      # noqa: E402
import doc_uploader     # noqa: E402
import build_import_bundle  # noqa: E402

PASS, FAIL = 0, 0


def check(label: str, cond: bool, detail: str = "") -> None:
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  PASS  {label}")
    else:
        FAIL += 1
        print(f"  FAIL  {label}  {detail}")


# --- faithful app DB (documents at migration 7) ----------------------------

APP_SCHEMA = r"""
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('SuperAdmin','Admin','Officer','Receiving')),
    is_active INTEGER NOT NULL DEFAULT 1,
    force_pw_change INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE TABLE documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_path TEXT NOT NULL,
    document_type TEXT NOT NULL,
    sender TEXT NOT NULL,
    office TEXT NOT NULL DEFAULT '',
    date_received TEXT NOT NULL,
    scanned_by INTEGER NOT NULL REFERENCES users(id),
    scanned_at TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('Received','Pending','For Approval','Released','Returned')),
    page_count INTEGER NOT NULL DEFAULT 1,
    archived INTEGER NOT NULL DEFAULT 0,
    archived_at TEXT,
    remarks TEXT,
    updated_at TEXT NOT NULL,
    owner_email TEXT
);
CREATE TABLE offices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
"""


def make_app_db(path: str, instance_id: str, archive: str) -> None:
    conn = sqlite3.connect(path)
    conn.execute("PRAGMA foreign_keys=ON")
    conn.executescript(APP_SCHEMA)
    conn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at) "
        "VALUES (?,?,?,1,0,?)",
        (f"officer{instance_id}", "x", "Officer", synclib.now_iso()),
    )
    conn.execute("INSERT INTO settings (key, value) VALUES ('archive_folder', ?)", (archive,))
    conn.execute(
        "INSERT INTO offices (name, is_active, created_at) VALUES ('Records Section', 1, ?)",
        (synclib.now_iso(),),
    )
    conn.commit()
    conn.close()


def add_document(path: str, archive: str, filename: str, pdf_bytes: bytes, **fields) -> int:
    os.makedirs(archive, exist_ok=True)
    with open(os.path.join(archive, filename), "wb") as fh:
        fh.write(pdf_bytes)
    conn = sqlite3.connect(path)
    conn.execute("PRAGMA foreign_keys=ON")
    uid = conn.execute("SELECT id FROM users LIMIT 1").fetchone()[0]
    now = synclib.now_iso()
    row = {
        "file_path": filename,
        "document_type": "Memo",
        "sender": "Records Section",
        "office": "Records Section",
        "date_received": "2026-10-21",
        "scanned_by": uid,
        "scanned_at": now,
        "status": "Received",
        "page_count": 1,
        "archived": 0,
        "remarks": None,
        "updated_at": now,
        "owner_email": "owner@example.gov",
    }
    row.update(fields)
    cols = ",".join(row)
    ph = ",".join("?" for _ in row)
    cur = conn.execute(f"INSERT INTO documents ({cols}) VALUES ({ph})", list(row.values()))
    conn.commit()
    rowid = cur.lastrowid
    conn.close()
    return rowid


def cfg_for(instance_id, app_db, archive, central_db, staging, **over) -> dict:
    c = {
        "instance_id": instance_id,
        "app_db_path": app_db,
        "archive_folder": archive,
        "central_db_path": central_db,
        "poll_interval_seconds": 1,
        "tables": ["documents", "offices"],
        "enable_writeback": False,
        "writeback_dry_run": True,
        "staging_dir": staging,
        "cloudgate": {"mode": "stub"},
        "capacity_gb": 100,
        "capacity_warn_gb": 80,
    }
    c.update(over)
    return c


def cx(central_db):
    conn = sqlite3.connect(central_db)
    conn.row_factory = sqlite3.Row
    return conn


def main() -> int:
    work = tempfile.mkdtemp(prefix="arkeo_sync_test_")
    print(f"workdir: {work}\n")
    central = os.path.join(work, "central", "central.db")

    inst = {}
    for i in ("1", "2"):
        app_db = os.path.join(work, f"i{i}", "arkeo.db")
        archive = os.path.join(work, f"i{i}", "archive")
        staging = os.path.join(work, f"i{i}", "staging")
        os.makedirs(os.path.dirname(app_db), exist_ok=True)
        make_app_db(app_db, i, archive)
        inst[i] = cfg_for(i, app_db, archive, central, staging)

    pdf_a = b"%PDF-1.4 unique-A\n" + b"A" * 1200 + b"\n%%EOF"
    pdf_b = b"%PDF-1.4 shared-B\n" + b"B" * 2400 + b"\n%%EOF"
    hash_a = hashlib.sha256(pdf_a).hexdigest()
    hash_b = hashlib.sha256(pdf_b).hexdigest()

    # === 1 & 2: propagate + idempotent ===================================
    print("[1,2] propagate + idempotent")
    add_document(inst["1"]["app_db_path"], inst["1"]["archive_folder"], "docA.pdf", pdf_a,
                 document_type="Memo-A")
    sync_daemon.run_cycle(inst["1"])
    time.sleep(0.03)
    sync_daemon.run_cycle(inst["1"])  # second cycle must be a no-op

    c = cx(central)
    n_a = c.execute(
        "SELECT COUNT(*) FROM sync_records WHERE source_instance='1' AND logical_id=?", (hash_a,)
    ).fetchone()[0]
    check("docA produces exactly one central record", n_a == 1, f"got {n_a}")
    man_a = c.execute("SELECT size, ext, pending FROM doc_manifest WHERE hash=?", (hash_a,)).fetchone()
    check("docA file in manifest once", man_a is not None)
    check("manifest size matches PDF", man_a and man_a["size"] == len(pdf_a),
          f"{man_a['size'] if man_a else None} vs {len(pdf_a)}")
    check("manifest ext is .pdf", man_a and man_a["ext"] == ".pdf")
    cap = c.execute("SELECT total_bytes FROM storage_usage WHERE id=1").fetchone()[0]
    check("capacity counted docA once (idempotent)", cap == len(pdf_a), f"got {cap}")
    c.close()

    # === 3 & 4: dedup across instances + conflict ========================
    print("[3,4] cross-instance dedup + conflict")
    # Same PDF bytes on both instances, but a differing status field.
    add_document(inst["1"]["app_db_path"], inst["1"]["archive_folder"], "docB.pdf", pdf_b,
                 document_type="Memo-B", status="Received")
    add_document(inst["2"]["app_db_path"], inst["2"]["archive_folder"], "docB.pdf", pdf_b,
                 document_type="Memo-B", status="For Approval")
    sync_daemon.run_cycle(inst["1"])
    time.sleep(0.03)
    sync_daemon.run_cycle(inst["2"])

    c = cx(central)
    man_b_rows = c.execute("SELECT COUNT(*) FROM doc_manifest WHERE hash=?", (hash_b,)).fetchone()[0]
    check("shared PDF deduped to one manifest row", man_b_rows == 1, f"got {man_b_rows}")
    idmap = c.execute("SELECT COUNT(*) FROM id_map WHERE logical_id=?", (hash_b,)).fetchone()[0]
    check("both instances linked under one logical id", idmap == 2, f"got {idmap}")
    conf = c.execute(
        "SELECT value_a, value_b FROM conflicts WHERE logical_id=? AND field_name='status' "
        "AND resolution IS NULL", (hash_b,)
    ).fetchone()
    check("status conflict flagged for human review", conf is not None)
    check("conflict captured both differing values",
          conf and {conf["value_a"], conf["value_b"]} == {"Received", "For Approval"},
          f"{dict(conf) if conf else None}")
    c.close()

    # === 5 & 6: write-back + loop prevention =============================
    print("[5,6] write-back into a live DB + loop prevention")
    inst["2"]["enable_writeback"] = True
    inst["2"]["writeback_dry_run"] = False
    time.sleep(0.03)
    sync_daemon.run_cycle(inst["2"])  # pulls instance 1's unique docA into instance 2

    a2 = sqlite3.connect(inst["2"]["app_db_path"])
    a2.row_factory = sqlite3.Row
    pulled = a2.execute("SELECT * FROM documents WHERE document_type='Memo-A'").fetchone()
    check("instance 2 live DB received docA via write-back", pulled is not None)
    if pulled:
        u = a2.execute("SELECT username, is_active FROM users WHERE id=?",
                       (pulled["scanned_by"],)).fetchone()
        check("scanned_by remapped to a real local user", u is not None)
        check("write-back user created as inactive placeholder",
              u and u["is_active"] == 0, f"{dict(u) if u else None}")
    a2.close()

    time.sleep(0.03)
    sync_daemon.run_cycle(inst["2"])  # must NOT re-emit the mirrored docA as instance 2's own
    c = cx(central)
    leaked = c.execute(
        "SELECT COUNT(*) FROM sync_records WHERE source_instance='2' AND logical_id=?", (hash_a,)
    ).fetchone()[0]
    check("mirrored docA not re-pushed as instance 2's record (no loop)", leaked == 0, f"got {leaked}")
    c.close()

    # === 7: soft delete ==================================================
    print("[7] soft delete (never hard delete)")
    d1 = sqlite3.connect(inst["1"]["app_db_path"])
    d1.execute("DELETE FROM documents WHERE document_type='Memo-A'")
    d1.commit()
    d1.close()
    time.sleep(0.03)
    sync_daemon.run_cycle(inst["1"])

    c = cx(central)
    del_row = c.execute(
        "SELECT deleted FROM sync_records WHERE source_instance='1' AND logical_id=?", (hash_a,)
    ).fetchone()
    check("docA soft-deleted centrally", del_row and del_row["deleted"] == 1,
          f"{dict(del_row) if del_row else None}")
    still_there = c.execute(
        "SELECT COUNT(*) FROM sync_records WHERE source_instance='1' AND logical_id=?", (hash_a,)
    ).fetchone()[0]
    check("soft delete keeps the row (audit trail), not a hard delete", still_there == 1)
    c.close()

    # === 8 & 9: import bundle ============================================
    print("[8,9] import bundle")
    out = os.path.join(work, "bundle")
    summary = build_import_bundle.build(inst["1"], out)

    check("bundle central.db snapshot exists", os.path.isfile(os.path.join(out, "central.db")))
    with open(os.path.join(out, "documents.json"), encoding="utf-8") as fh:
        docs = json.load(fh)
    types = {d["fields"].get("document_type") for d in docs}
    check("live docB present in bundle", "Memo-B" in types, f"types={types}")
    check("soft-deleted docA excluded from live bundle", "Memo-A" not in types, f"types={types}")
    with open(os.path.join(out, "conflicts.json"), encoding="utf-8") as fh:
        bundle_conf = json.load(fh)
    check("open conflict carried into bundle for review", len(bundle_conf) >= 1)
    with open(os.path.join(out, "doc_manifest.json"), encoding="utf-8") as fh:
        bundle_man = json.load(fh)
    hashes = {m["hash"] for m in bundle_man}
    check("bundle manifest content-addressed (both PDFs)", {hash_a, hash_b} <= hashes)
    # snapshot central.db is independently loadable
    snap = sqlite3.connect(os.path.join(out, "central.db"))
    snap_docs = snap.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='documents'").fetchone()[0]
    snap.close()
    check("bundle central.db loads and holds history", snap_docs >= 3, f"got {snap_docs}")
    check("summary reports live documents", summary["live_documents"] >= 1)

    # === 10: auto-adjusting instance identity ============================
    print("[10] auto-adjusting instance id (count not hard-coded)")
    auto_staging = os.path.join(work, "auto-staging")
    auto_cfg = {"instance_id": "auto", "staging_dir": auto_staging}
    id1 = synclib.resolve_instance_id(auto_cfg)
    id2 = synclib.resolve_instance_id(auto_cfg)
    check("auto id is generated", bool(id1))
    check("auto id is stable across runs (persisted)", id1 == id2, f"{id1} vs {id2}")
    check("auto id persisted to staging", os.path.isfile(os.path.join(auto_staging, "instance_id")))
    fresh = synclib.resolve_instance_id(
        {"instance_id": "auto", "staging_dir": os.path.join(work, "auto-staging-2")}
    )
    check("a new machine self-assigns a distinct id", fresh != id1, f"{fresh} vs {id1}")
    check("explicit instance_id is respected (not overridden)",
          synclib.resolve_instance_id({"instance_id": "7", "staging_dir": auto_staging}) == "7")

    # --- done ---
    print(f"\n{'='*48}\nRESULT: {PASS} passed, {FAIL} failed\n{'='*48}")
    try:
        shutil.rmtree(work, ignore_errors=True)
    except OSError:
        pass
    return 0 if FAIL == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
