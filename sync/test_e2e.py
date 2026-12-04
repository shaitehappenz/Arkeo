"""End-to-end test for the Phase 2 internet client/server sync.

Starts the real HTTP server in-process (localhost) and runs 4 throwaway Arkeo
instances against it, asserting the behaviour the 5 office machines rely on:

  1. OFFLINE      a scan made while "offline" is kept locally and pushes later.
  2. CENTRALIZED  pushed documents land in the central store with their PDF in
                  the server's content-addressed blob store.
  3. VIEW-ALL     with write-back on, each machine receives the OTHER machines'
                  documents into its own Arkeo DB, PDF downloaded so the viewer
                  works, and the scanning user remapped by username.
  4. USERS/ROLES  a user created on one machine (role Receiving) appears on
                  another — so logins and roles work everywhere, even offline.
  5. OFFICES      reference data propagates.
  6. BUDGETS      budgets are centralized (pushed up) for backup / central view.
  7. DEDUP        the same PDF from two machines is one blob + one logical id.
  8. CONFLICT     a differing field on that shared doc is flagged for review.
  9. SOFT-DELETE  deleting locally soft-deletes centrally and is NOT hard-applied
                  to other machines.
  10. IDEMPOTENT  running every cycle twice creates no duplicates.
  11. RESILIENT   a cycle with the server unreachable defers cleanly.

Run:  python test_e2e.py   (exit 0 = all passed)
"""
from __future__ import annotations

import hashlib
import os
import shutil
import sqlite3
import sys
import tempfile
import threading
import uuid
from http.server import ThreadingHTTPServer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib      # noqa: E402
import server       # noqa: E402
import client       # noqa: E402

PASS = FAIL = 0


def check(label, cond, detail=""):
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  PASS  {label}")
    else:
        FAIL += 1
        print(f"  FAIL  {label}  {detail}")


APP_SCHEMA = r"""
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('SuperAdmin','Admin','Officer','Receiving')),
    is_active INTEGER NOT NULL DEFAULT 1, force_pw_change INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE documents (
    id INTEGER PRIMARY KEY AUTOINCREMENT, file_path TEXT NOT NULL, document_type TEXT NOT NULL,
    sender TEXT NOT NULL, office TEXT NOT NULL DEFAULT '', date_received TEXT NOT NULL,
    scanned_by INTEGER NOT NULL REFERENCES users(id), scanned_at TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('Received','Pending','For Approval','Released','Returned')),
    page_count INTEGER NOT NULL DEFAULT 1, archived INTEGER NOT NULL DEFAULT 0, archived_at TEXT,
    remarks TEXT, updated_at TEXT NOT NULL, owner_email TEXT);
CREATE TABLE offices (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE,
    is_active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE budgets (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT,
    initial_amount INTEGER NOT NULL DEFAULT 0, created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE budget_transactions (id INTEGER PRIMARY KEY AUTOINCREMENT,
    budget_id INTEGER NOT NULL REFERENCES budgets(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('SUPPLEMENT','DEDUCTION')), amount INTEGER NOT NULL,
    particulars TEXT NOT NULL, reference TEXT, created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, txn_date TEXT, payee TEXT, category TEXT);
"""


def make_app(path, archive, super_user):
    conn = sqlite3.connect(path)
    conn.execute("PRAGMA foreign_keys=ON")
    conn.executescript(APP_SCHEMA)
    conn.execute("INSERT INTO users (username,password_hash,role,created_at) VALUES (?,?,?,?)",
                 (super_user, "h", "SuperAdmin", synclib.now_iso()))
    conn.execute("INSERT INTO settings (key,value) VALUES ('archive_folder',?)", (archive,))
    conn.commit()
    conn.close()


def add_doc(path, archive, pdf_bytes, fname=None, **fields):
    os.makedirs(archive, exist_ok=True)
    fname = fname or f"{__import__('datetime').date.today():%Y%m%d}-{uuid.uuid4().hex}.pdf"
    with open(os.path.join(archive, fname), "wb") as fh:
        fh.write(pdf_bytes)
    conn = sqlite3.connect(path)
    conn.execute("PRAGMA foreign_keys=ON")
    uid = conn.execute("SELECT id FROM users LIMIT 1").fetchone()[0]
    now = synclib.now_iso()
    row = {"file_path": fname, "document_type": "Memo", "sender": "Records",
           "office": "Records", "date_received": "2026-10-21", "scanned_by": uid,
           "scanned_at": now, "status": "Received", "page_count": 1, "archived": 0,
           "remarks": None, "updated_at": now, "owner_email": "o@x.gov"}
    row.update(fields)
    cols = ",".join(row); ph = ",".join("?" for _ in row)
    conn.execute(f"INSERT INTO documents ({cols}) VALUES ({ph})", list(row.values()))
    conn.commit(); conn.close()


def add_user(path, username, role):
    conn = sqlite3.connect(path)
    conn.execute("INSERT INTO users (username,password_hash,role,created_at) VALUES (?,?,?,?)",
                 (username, "h", role, synclib.now_iso()))
    conn.commit(); conn.close()


def add_office(path, name):
    conn = sqlite3.connect(path)
    conn.execute("INSERT INTO offices (name,is_active,created_at) VALUES (?,1,?)", (name, synclib.now_iso()))
    conn.commit(); conn.close()


def add_budget(path, title):
    conn = sqlite3.connect(path)
    uid = conn.execute("SELECT id FROM users LIMIT 1").fetchone()[0]
    now = synclib.now_iso()
    cur = conn.execute("INSERT INTO budgets (title,description,initial_amount,created_by,created_at,updated_at) "
                       "VALUES (?,?,?,?,?,?)", (title, "d", 100000, uid, now, now))
    bid = cur.lastrowid
    conn.execute("INSERT INTO budget_transactions (budget_id,kind,amount,particulars,created_by,created_at) "
                 "VALUES (?,?,?,?,?,?)", (bid, "DEDUCTION", 2500, "supplies", uid, now))
    conn.commit(); conn.close()


def cx(db):
    c = sqlite3.connect(db); c.row_factory = sqlite3.Row; return c


def cfg_for(iid, work, port, token, writeback):
    app = os.path.join(work, iid, "arkeo.db")
    archive = os.path.join(work, iid, "archive")
    staging = os.path.join(work, iid, "staging")
    os.makedirs(os.path.dirname(app), exist_ok=True)
    make_app(app, archive, f"super_{iid}")
    return {"instance_id": iid, "app_db_path": app, "archive_folder": archive,
            "central_url": f"http://127.0.0.1:{port}", "auth_token": token,
            "staging_dir": staging, "enable_writeback": writeback, "writeback_dry_run": False}


def main():
    work = tempfile.mkdtemp(prefix="arkeo_e2e_")
    print(f"workdir: {work}\n")
    token = "test-token-123"
    central_db = os.path.join(work, "central", "central.db")
    blob_dir = os.path.join(work, "central", "blobs")

    srv = server.Server({"central_db_path": central_db, "blob_dir": blob_dir, "token": token})
    httpd = ThreadingHTTPServer(("127.0.0.1", 0), server.make_handler(srv))
    port = httpd.server_address[1]
    threading.Thread(target=httpd.serve_forever, daemon=True).start()

    central = cx(central_db)

    pdf_a = b"%PDF-1.4 docA " + b"A" * 800
    pdf_b = b"%PDF-1.4 docB " + b"B" * 900
    pdf_shared = b"%PDF-1.4 shared " + b"S" * 1000
    h_a = hashlib.sha256(pdf_a).hexdigest()
    h_b = hashlib.sha256(pdf_b).hexdigest()
    h_shared = hashlib.sha256(pdf_shared).hexdigest()

    # inst1 & inst2 are viewers (write-back ON); inst3 & inst4 are pure sources.
    c1 = cfg_for("1", work, port, token, writeback=True)
    c2 = cfg_for("2", work, port, token, writeback=True)
    c3 = cfg_for("3", work, port, token, writeback=False)
    c4 = cfg_for("4", work, port, token, writeback=False)

    # === 1. OFFLINE: scan on inst1 without syncing ===
    print("[1] offline scan kept locally")
    add_doc(c1["app_db_path"], c1["archive_folder"], pdf_a, document_type="Memo-A")
    add_user(c1["app_db_path"], "clerk1", "Receiving")
    add_office(c1["app_db_path"], "Mayor Office")
    add_budget(c1["app_db_path"], "Infra Fund")
    n_local = cx(c1["app_db_path"]).execute("SELECT COUNT(*) FROM documents").fetchone()[0]
    check("scan persisted locally while offline", n_local == 1)
    n_central_before = central.execute("SELECT COUNT(*) FROM sync_records WHERE logical_id=?", (h_a,)).fetchone()[0]
    check("nothing in central yet (not synced)", n_central_before == 0)

    # === bring everyone online ===
    add_doc(c2["app_db_path"], c2["archive_folder"], pdf_b, document_type="Memo-B")
    add_doc(c3["app_db_path"], c3["archive_folder"], pdf_shared, document_type="Memo-S", status="Received")
    add_doc(c4["app_db_path"], c4["archive_folder"], pdf_shared, document_type="Memo-S", status="For Approval")

    # Sources push first, then viewers push+pull.
    client.run_cycle(c3); client.run_cycle(c4)
    client.run_cycle(c1); client.run_cycle(c2)
    client.run_cycle(c1); client.run_cycle(c2)  # second pass so each pulls the other

    # === 2. CENTRALIZED + blob store ===
    print("[2] centralized records + blob store")
    rec_a = central.execute("SELECT source_instance FROM sync_records WHERE logical_id=? AND source_table='documents'", (h_a,)).fetchone()
    check("docA reached central store", rec_a is not None and rec_a["source_instance"] == "1")
    man = central.execute("SELECT size FROM doc_manifest WHERE hash=?", (h_a,)).fetchone()
    check("docA PDF stored in blob manifest", man is not None and man["size"] == len(pdf_a))
    check("blob file on disk", srv.find_blob(h_a) is not None)

    # === 3. VIEW-ALL via write-back ===
    print("[3] each machine receives the others' documents")
    d2 = cx(c2["app_db_path"]).execute("SELECT * FROM documents WHERE document_type='Memo-A'").fetchone()
    check("inst2 received docA (write-back)", d2 is not None)
    check("inst2 downloaded docA PDF locally",
          d2 is not None and os.path.isfile(os.path.join(c2["archive_folder"], d2["file_path"])))
    if d2:
        u = cx(c2["app_db_path"]).execute("SELECT username FROM users WHERE id=?", (d2["scanned_by"],)).fetchone()
        check("docA scanner remapped to a local user", u is not None)
    d1 = cx(c1["app_db_path"]).execute("SELECT 1 FROM documents WHERE document_type='Memo-B'").fetchone()
    check("inst1 received docB (write-back)", d1 is not None)

    # === 4. USERS / ROLES propagate ===
    print("[4] users + roles propagate")
    clerk = cx(c2["app_db_path"]).execute("SELECT role FROM users WHERE username='clerk1'").fetchone()
    check("user 'clerk1' appears on inst2", clerk is not None)
    check("clerk1 keeps role Receiving", clerk is not None and clerk["role"] == "Receiving",
          f"{dict(clerk) if clerk else None}")

    # === 5. OFFICES propagate ===
    print("[5] offices propagate")
    off = cx(c2["app_db_path"]).execute("SELECT 1 FROM offices WHERE name='Mayor Office'").fetchone()
    check("office 'Mayor Office' appears on inst2", off is not None)

    # === 6. BUDGETS centralized + written back ===
    print("[6] budgets centralized and mirrored into each app")
    bud = central.execute("SELECT COUNT(*) FROM sync_records WHERE source_table='budgets'").fetchone()[0]
    check("budget pushed to central store", bud >= 1, f"got {bud}")
    b2 = cx(c2["app_db_path"]).execute("SELECT id FROM budgets WHERE title='Infra Fund'").fetchone()
    check("budget 'Infra Fund' mirrored into inst2", b2 is not None)
    if b2:
        tx = cx(c2["app_db_path"]).execute(
            "SELECT amount, kind FROM budget_transactions WHERE budget_id=?", (b2["id"],)).fetchone()
        check("its transaction mirrored and linked to the local budget",
              tx is not None and tx["amount"] == 2500 and tx["kind"] == "DEDUCTION",
              f"{dict(tx) if tx else None}")

    # === 7. DEDUP of the shared PDF ===
    print("[7] shared PDF deduped")
    blob_rows = central.execute("SELECT COUNT(*) FROM doc_manifest WHERE hash=?", (h_shared,)).fetchone()[0]
    check("shared PDF stored once", blob_rows == 1, f"got {blob_rows}")
    idmap = central.execute("SELECT COUNT(*) FROM id_map WHERE logical_id=?", (h_shared,)).fetchone()[0]
    check("shared doc linked to both source machines", idmap == 2, f"got {idmap}")

    # === 8. CONFLICT flagged ===
    print("[8] conflict flagged for review")
    conf = central.execute("SELECT value_a,value_b FROM conflicts WHERE logical_id=? AND field_name='status' AND resolution IS NULL", (h_shared,)).fetchone()
    check("status conflict logged", conf is not None)
    check("conflict keeps both values",
          conf is not None and {conf["value_a"], conf["value_b"]} == {"Received", "For Approval"},
          f"{dict(conf) if conf else None}")

    # === 9. SOFT-DELETE ===
    print("[9] soft delete, not hard-applied elsewhere")
    dc = sqlite3.connect(c1["app_db_path"]); dc.execute("DELETE FROM documents WHERE document_type='Memo-A'"); dc.commit(); dc.close()
    client.run_cycle(c1)
    delrow = central.execute("SELECT deleted FROM sync_records WHERE source_instance='1' AND logical_id=?", (h_a,)).fetchone()
    check("docA soft-deleted centrally", delrow is not None and delrow["deleted"] == 1)
    client.run_cycle(c2)
    still = cx(c2["app_db_path"]).execute("SELECT 1 FROM documents WHERE document_type='Memo-A'").fetchone()
    check("inst2 still keeps its copy (delete not hard-applied)", still is not None)

    # === 10. IDEMPOTENT ===
    print("[10] idempotent cycles")
    before = central.execute("SELECT COUNT(*) FROM sync_records").fetchone()[0]
    d2_before = cx(c2["app_db_path"]).execute("SELECT COUNT(*) FROM documents").fetchone()[0]
    client.run_cycle(c1); client.run_cycle(c2); client.run_cycle(c3); client.run_cycle(c4)
    after = central.execute("SELECT COUNT(*) FROM sync_records").fetchone()[0]
    d2_after = cx(c2["app_db_path"]).execute("SELECT COUNT(*) FROM documents").fetchone()[0]
    check("no new central records on re-run", after == before, f"{before} -> {after}")
    check("no duplicate local documents on re-run", d2_after == d2_before, f"{d2_before} -> {d2_after}")

    # === 11. RESILIENT: server unreachable defers ===
    print("[11] offline/unreachable server defers cleanly")
    bad = dict(c1); bad["central_url"] = "http://127.0.0.1:1"  # nothing listening
    res = client.run_cycle(bad)
    check("unreachable server -> deferred, no crash", res.get("deferred") == 1, f"{res}")

    httpd.shutdown()
    central.close()
    print(f"\n{'='*48}\nRESULT: {PASS} passed, {FAIL} failed\n{'='*48}")
    shutil.rmtree(work, ignore_errors=True)
    return 0 if FAIL == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
