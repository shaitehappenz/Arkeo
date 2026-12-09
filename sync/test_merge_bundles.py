"""Test merging 3 PCs' bundles into one de-duplicated Arkeo database.

Three PCs share one document (same PDF) and two share a user/office. After the
merge the shared document appears once, the shared user/office once, and the
unique documents all survive.
"""
from __future__ import annotations

import os
import shutil
import sqlite3
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib         # noqa: E402
import merge_bundles   # noqa: E402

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
  date_received TEXT NOT NULL, scanned_by INTEGER NOT NULL REFERENCES users(id), scanned_at TEXT NOT NULL,
  status TEXT NOT NULL, page_count INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0,
  archived_at TEXT, remarks TEXT, updated_at TEXT NOT NULL, owner_email TEXT);
CREATE TABLE offices (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
  is_active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE budgets (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT,
  initial_amount INTEGER NOT NULL DEFAULT 0, created_by INTEGER NOT NULL REFERENCES users(id),
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE budget_transactions (id INTEGER PRIMARY KEY AUTOINCREMENT,
  budget_id INTEGER NOT NULL REFERENCES budgets(id), kind TEXT NOT NULL, amount INTEGER NOT NULL,
  particulars TEXT NOT NULL, reference TEXT, created_by INTEGER NOT NULL REFERENCES users(id),
  created_at TEXT NOT NULL, txn_date TEXT, payee TEXT, category TEXT);
"""


def make_bundle(root, name, user, office, docs):
    """docs = list of (document_type, pdf_bytes)."""
    bdir = os.path.join(root, name)
    pdfs = os.path.join(bdir, "pdfs")
    os.makedirs(pdfs, exist_ok=True)
    c = sqlite3.connect(os.path.join(bdir, "arkeo.db"))
    c.executescript(SCHEMA)
    now = synclib.now_iso()
    c.execute("INSERT INTO users (username,password_hash,role,created_at) VALUES (?,?,?,?)",
              (user, "h", "Officer", now))
    c.execute("INSERT INTO settings (key,value) VALUES ('archive_folder','C:/whatever')")
    c.execute("INSERT INTO offices (name,is_active,created_at) VALUES (?,1,?)", (office, now))
    for i, (dtype, pdf) in enumerate(docs):
        fn = f"{name}-{i}.pdf"
        with open(os.path.join(pdfs, fn), "wb") as fh:
            fh.write(pdf)
        c.execute("INSERT INTO documents (file_path,document_type,sender,date_received,scanned_by,"
                  "scanned_at,status,updated_at) VALUES (?,?,?,?,?,?,?,?)",
                  (fn, dtype, "X", "2026-10-21", 1, now, "Received", now))
    c.commit(); c.close()
    return bdir


def main():
    work = tempfile.mkdtemp(prefix="arkeo_mergetest_")
    shared = b"%PDF shared " + b"S" * 500      # same bytes on all three PCs
    a = b"%PDF a " + b"A" * 300
    b = b"%PDF b " + b"B" * 300
    cc = b"%PDF c " + b"C" * 300

    # PC1 and PC2 share user "clerk" and office "Records"; PC3 has its own.
    b1 = make_bundle(work, "PC1", "clerk", "Records", [("Memo-A", a), ("Memo-Shared", shared)])
    b2 = make_bundle(work, "PC2", "clerk", "Records", [("Memo-Shared", shared), ("Memo-B", b)])
    b3 = make_bundle(work, "PC3", "mayor", "Mayor Office", [("Memo-Shared", shared), ("Memo-C", cc)])

    out = os.path.join(work, "merged")
    print("[merge] consolidating 3 PCs, de-duplicating")
    report = merge_bundles.merge([b1, b2, b3], out)

    db = os.path.join(out, "arkeo.db")
    c = sqlite3.connect(db); c.row_factory = sqlite3.Row
    docs = c.execute("SELECT COUNT(*) FROM documents").fetchone()[0]
    check("4 unique documents kept (A, Shared x1, B, C)", docs == 4, f"got {docs}")
    shared_count = c.execute("SELECT COUNT(*) FROM documents WHERE document_type='Memo-Shared'").fetchone()[0]
    check("shared document de-duplicated to one", shared_count == 1, f"got {shared_count}")
    users = c.execute("SELECT COUNT(*) FROM users").fetchone()[0]
    check("users de-duplicated (clerk once + mayor = 2)", users == 2, f"got {users}")
    offices = c.execute("SELECT COUNT(*) FROM offices").fetchone()[0]
    check("offices de-duplicated (Records once + Mayor Office = 2)", offices == 2, f"got {offices}")
    pdfcount = len([f for f in os.listdir(os.path.join(out, "pdfs")) if f.endswith(".pdf")])
    check("only unique PDFs copied (4)", pdfcount == 4, f"got {pdfcount}")
    # FK integrity: every document's scanned_by points to a real user.
    orphan = c.execute("SELECT COUNT(*) FROM documents d LEFT JOIN users u ON u.id=d.scanned_by "
                       "WHERE u.id IS NULL").fetchone()[0]
    check("no orphaned document owners after remap", orphan == 0, f"got {orphan}")
    c.close()

    # Report reflects duplicates skipped.
    dupes = sum(b.get("documents_duplicate", 0) for b in report["bundles"])
    check("report shows shared doc skipped as duplicate (2x)", dupes == 2, f"got {dupes}")

    print(f"\n{'='*46}\nRESULT: {PASS} passed, {FAIL} failed\n{'='*46}")
    shutil.rmtree(work, ignore_errors=True)
    return 0 if FAIL == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
