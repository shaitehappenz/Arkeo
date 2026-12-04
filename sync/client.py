"""Phase 2 — Arkeo sync client (runs on each of the 5 machines).

Talks to the central server (server.py) over HTTP(S). Each cycle:
  PUSH  this machine's rows UP to the central store (read-only on the live app
        DB, so it can run while Arkeo is open). PDFs are uploaded to the server's
        content-addressed blob store first, deduped by SHA-256.
  PULL  other machines' rows DOWN and (if write-back is enabled and the app is
        closed) write them into this machine's live Arkeo DB so every machine
        shows all records. User foreign keys are remapped by username; documents'
        PDFs are downloaded locally so the in-app viewer keeps working; remote
        deletes are logged, never hard-applied.

Offline is a non-event: if the server is unreachable, the cycle logs and retries
next time. Nothing is lost — the scan already lives in the local DB.

Usage:
  python client.py --config client.config.json --once
  python client.py --config client.config.json            # loop
"""
from __future__ import annotations

import argparse
import json
import os
import sqlite3
import ssl
import sys
import time
import urllib.error
import urllib.request

import synclib

# Pushed UP to the central store (centralized + backed up).
PUSH_TABLES = ["users", "offices", "documents", "budgets", "budget_transactions"]
# Written BACK into the live app DB (so each machine shows all records).
# Order matters: budgets before budget_transactions (the child remaps to its parent).
WRITEBACK_TABLES = ["users", "offices", "budgets", "budget_transactions", "documents"]

# Columns that identify a row's logical identity across machines.
NATURAL_KEY = {
    "offices": "name",
    "users": "username",
}


# --- HTTP ------------------------------------------------------------------

class Central:
    def __init__(self, base_url: str, token: str, insecure: bool = False):
        self.base = base_url.rstrip("/")
        self.token = token
        self.ctx = None
        if base_url.lower().startswith("https") and insecure:
            self.ctx = ssl.create_default_context()
            self.ctx.check_hostname = False
            self.ctx.verify_mode = ssl.CERT_NONE

    def _req(self, method: str, path: str, data: bytes | None = None, ctype="application/json"):
        req = urllib.request.Request(self.base + path, data=data, method=method)
        req.add_header("Authorization", f"Bearer {self.token}")
        if data is not None:
            req.add_header("Content-Type", ctype)
        return urllib.request.urlopen(req, timeout=30, context=self.ctx)

    def health(self) -> bool:
        try:
            with self._req("GET", "/health") as r:
                return json.loads(r.read()).get("ok", False)
        except Exception:
            return False

    def blob_exists(self, h: str) -> bool:
        try:
            self._req("HEAD", f"/blob/{h}")
            return True
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return False
            raise

    def put_blob(self, h: str, ext: str, data: bytes):
        with self._req("PUT", f"/blob/{h}?ext={ext}", data=data, ctype="application/octet-stream") as r:
            return json.loads(r.read())

    def get_blob(self, h: str) -> bytes:
        with self._req("GET", f"/blob/{h}") as r:
            return r.read()

    def push(self, instance, table, rows, all_rowids) -> dict:
        body = json.dumps({"instance_id": instance, "table": table,
                           "rows": rows, "all_rowids": all_rowids}).encode()
        with self._req("POST", "/push", data=body) as r:
            return json.loads(r.read())

    def pull(self, instance, table, since) -> dict:
        from urllib.parse import quote
        path = f"/pull?instance={quote(instance)}&table={quote(table)}&since={quote(since)}"
        with self._req("GET", path) as r:
            return json.loads(r.read())


# --- logical identity + payloads ------------------------------------------

def logical_for(table, row, me, archive):
    if table == "documents":
        return synclib.logical_id_for_document(row, archive)
    if table in NATURAL_KEY:
        key = str(row.get(NATURAL_KEY[table], "")).strip().lower()
        return f"{table}:{key}", None
    # budgets and anything else: instance-scoped (mirror, no cross-instance dedup).
    return f"{table}:{me}:{row.get('id')}", None


def build_payload(table, row, user_names, me):
    d = dict(row)
    if table == "documents":
        d["_scanned_by_username"] = user_names.get(d.get("scanned_by"))
    if table == "budgets":
        d["_created_by_username"] = user_names.get(d.get("created_by"))
    if table == "budget_transactions":
        d["_created_by_username"] = user_names.get(d.get("created_by"))
        # Link to the parent budget by ITS logical id so the child can be
        # remapped to the locally-written budget on the receiving machine.
        d["_budget_logical"] = f"budgets:{me}:{d.get('budget_id')}"
    return d


# --- shadow DB (loop prevention) ------------------------------------------

def open_shadow(cfg):
    staging = synclib.expand(cfg.get("staging_dir") or os.getcwd())
    os.makedirs(staging, exist_ok=True)
    s = sqlite3.connect(os.path.join(staging, "sync_shadow.db"), timeout=5.0)
    s.execute("CREATE TABLE IF NOT EXISTS mirrored (source_table TEXT, logical_id TEXT, "
              "local_rowid INTEGER, PRIMARY KEY (source_table, logical_id))")
    s.commit()
    return s


def shadow_has(s, table, logical):
    return s.execute("SELECT 1 FROM mirrored WHERE source_table=? AND logical_id=?",
                     (table, logical)).fetchone() is not None


def shadow_mark(s, table, logical, rowid):
    s.execute("INSERT OR REPLACE INTO mirrored (source_table, logical_id, local_rowid) VALUES (?,?,?)",
              (table, logical, rowid))
    s.commit()


def shadow_local(s, table, logical):
    row = s.execute("SELECT local_rowid FROM mirrored WHERE source_table=? AND logical_id=?",
                    (table, logical)).fetchone()
    return row[0] if row else None


def _mark_mirrored(s, table, source_logical, local_rowid, me):
    """Record a written-back row under TWO logical ids: the source's logical (so a
    re-pull skips it) AND the logical this machine WOULD assign on push (so the
    daemon never re-emits the mirrored row — prevents an instance-scoped-id loop)."""
    shadow_mark(s, table, source_logical, local_rowid)
    shadow_mark(s, table, f"{table}:{me}:{local_rowid}", local_rowid)


# --- PUSH ------------------------------------------------------------------

def push_all(central: Central, cfg, me, archive, shadow):
    app = synclib.connect(cfg["app_db_path"], readonly=True)
    pushed = 0
    try:
        user_names = {u["id"]: u["username"] for u in app.execute("SELECT id, username FROM users")}
        for table in PUSH_TABLES:
            try:
                local = list(app.execute(f"SELECT * FROM {table}"))
            except sqlite3.Error:
                continue  # table absent on this build
            rows = []
            all_rowids = []
            for r in local:
                d = build_payload(table, r, user_names, me)
                rowid = d["id"]
                all_rowids.append(rowid)
                # Skip rows we pulled in from others (don't bounce them back up).
                logical, file_hash = logical_for(table, d, me, archive)
                if shadow_has(shadow, table, logical):
                    continue
                if table == "documents" and file_hash:
                    _ensure_blob_uploaded(central, d, archive, file_hash)
                rows.append({"rowid": rowid, "logical_id": logical,
                             "file_hash": file_hash, "payload": d})
            res = central.push(me, table, rows, all_rowids)
            pushed += res.get("pushed", 0)
    finally:
        app.close()
    return pushed


def _ensure_blob_uploaded(central, row, archive, file_hash):
    path = synclib.resolved_file_path(row, archive)
    if not (path and os.path.isfile(path)):
        return
    if central.blob_exists(file_hash):
        return
    ext = os.path.splitext(path)[1].lower() or ".pdf"
    with open(path, "rb") as fh:
        central.put_blob(file_hash, ext, fh.read())


# --- PULL / write-back -----------------------------------------------------

def ensure_local_user(appconn, username):
    if not username:
        username = "synced"
    row = appconn.execute("SELECT id FROM users WHERE username=?", (username,)).fetchone()
    if row:
        return row["id"]
    appconn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at) "
        "VALUES (?,?,?,0,0,?)", (username, "x-synced-placeholder", "Receiving", synclib.now_iso()),
    )
    return appconn.execute("SELECT id FROM users WHERE username=?", (username,)).fetchone()["id"]


def pull_all(central: Central, cfg, me, archive, shadow):
    if not cfg.get("enable_writeback"):
        return 0, 0
    if not synclib.app_write_available(cfg["app_db_path"]):
        return 0, 1  # deferred: app is open / DB locked
    state = _load_cursors(cfg)
    applied = 0
    app = synclib.connect(cfg["app_db_path"])
    try:
        for table in WRITEBACK_TABLES:
            since = state.get(table, "1970-01-01T00:00:00Z")
            res = central.pull(me, table, since)
            valid = {c[1] for c in app.execute(f"PRAGMA table_info({table})").fetchall()}
            for rec in res["rows"]:
                applied += _apply_one(central, app, shadow, table, rec, valid, archive, cfg)
            state[table] = res["cursor"]
        app.commit()
    finally:
        app.close()
    _save_cursors(cfg, state)
    return applied, 0


def _apply_one(central, app, shadow, table, rec, valid, archive, cfg):
    logical = rec["logical_id"]
    payload = rec["payload"]
    if rec["deleted"]:
        return 0  # deletes are logged centrally, never hard-applied locally
    if cfg.get("writeback_dry_run", True):
        return 1
    if table == "users":
        _upsert_by_key(app, "users", "username", payload, valid,
                       update_cols=["password_hash", "role", "is_active", "force_pw_change"])
        return 1
    if table == "offices":
        _upsert_by_key(app, "offices", "name", payload, valid, update_cols=["is_active"])
        return 1
    if table == "budgets":
        if shadow_has(shadow, "budgets", logical):
            return 0
        uid = ensure_local_user(app, payload.get("_created_by_username"))
        data = {k: v for k, v in payload.items() if k in valid and k != "id" and not k.startswith("_")}
        data["created_by"] = uid
        cols = ",".join(data); ph = ",".join("?" for _ in data)
        cur = app.execute(f"INSERT INTO budgets ({cols}) VALUES ({ph})", list(data.values()))
        _mark_mirrored(shadow, "budgets", logical, cur.lastrowid, cfg["instance_id"])
        return 1
    if table == "budget_transactions":
        if shadow_has(shadow, "budget_transactions", logical):
            return 0
        local_budget = shadow_local(shadow, "budgets", payload.get("_budget_logical"))
        if local_budget is None:
            return 0  # parent budget not mirrored yet; a later cycle will pick it up
        uid = ensure_local_user(app, payload.get("_created_by_username"))
        data = {k: v for k, v in payload.items() if k in valid and k != "id" and not k.startswith("_")}
        data["budget_id"] = local_budget
        data["created_by"] = uid
        cols = ",".join(data); ph = ",".join("?" for _ in data)
        cur = app.execute(f"INSERT INTO budget_transactions ({cols}) VALUES ({ph})", list(data.values()))
        _mark_mirrored(shadow, "budget_transactions", logical, cur.lastrowid, cfg["instance_id"])
        return 1
    if table == "documents":
        if shadow_has(shadow, table, logical):
            return 0
        _writeback_document(central, app, shadow, logical, payload, rec, valid, archive)
        return 1
    return 0


def _upsert_by_key(app, table, key, payload, valid, update_cols):
    # Exclude the remote row's id — local tables assign their own autoincrement id.
    data = {k: v for k, v in payload.items() if k in valid and k != "id" and not k.startswith("_")}
    if key not in data:
        return
    existing = app.execute(f"SELECT id FROM {table} WHERE {key}=?", (data[key],)).fetchone()
    if existing:
        sets = ",".join(f"{c}=?" for c in update_cols if c in data)
        if sets:
            app.execute(f"UPDATE {table} SET {sets} WHERE {key}=?",
                        [data[c] for c in update_cols if c in data] + [data[key]])
    else:
        cols = ",".join(data)
        ph = ",".join("?" for _ in data)
        app.execute(f"INSERT INTO {table} ({cols}) VALUES ({ph})", list(data.values()))


def _writeback_document(central, app, shadow, logical, payload, rec, valid, archive):
    # Download the PDF locally so Arkeo's in-app viewer works (never just a ref).
    fname = os.path.basename(payload.get("file_path") or f"{logical[:12]}{rec.get('ext') or '.pdf'}")
    os.makedirs(archive, exist_ok=True)
    dest = os.path.join(archive, fname)
    if rec.get("file_hash") and not os.path.exists(dest):
        try:
            with open(dest, "wb") as fh:
                fh.write(central.get_blob(rec["file_hash"]))
        except Exception:
            pass
    uid = ensure_local_user(app, payload.get("_scanned_by_username"))
    data = {k: v for k, v in payload.items() if k in valid and k != "id" and not k.startswith("_")}
    data["file_path"] = fname
    data["scanned_by"] = uid
    cols = ",".join(data)
    ph = ",".join("?" for _ in data)
    cur = app.execute(f"INSERT INTO documents ({cols}) VALUES ({ph})", list(data.values()))
    shadow_mark(shadow, "documents", logical, cur.lastrowid)


# --- cursors (per-table last-pulled, stored locally) ----------------------

def _cursor_path(cfg):
    return os.path.join(synclib.expand(cfg.get("staging_dir") or os.getcwd()), "pull_cursors.json")


def _load_cursors(cfg):
    p = _cursor_path(cfg)
    if os.path.isfile(p):
        with open(p, encoding="utf-8") as fh:
            return json.load(fh)
    return {}


def _save_cursors(cfg, state):
    with open(_cursor_path(cfg), "w", encoding="utf-8") as fh:
        json.dump(state, fh)


# --- cycle -----------------------------------------------------------------

def run_cycle(cfg):
    me = cfg["instance_id"] = synclib.resolve_instance_id(cfg)
    archive = synclib.read_archive_folder(cfg["app_db_path"], cfg.get("archive_folder"))
    central = Central(cfg["central_url"], cfg["auth_token"], cfg.get("insecure_tls", False))
    if not central.health():
        print(f"[{synclib.now_iso()}] offline / server unreachable - deferring")
        _write_status(cfg, online=False, pushed=0, pulled=0, deferred=1)
        return {"pushed": 0, "pulled": 0, "deferred": 1}
    shadow = open_shadow(cfg)
    try:
        pushed = push_all(central, cfg, me, archive, shadow)
        pulled, deferred = pull_all(central, cfg, me, archive, shadow)
        print(f"[{synclib.now_iso()}] {me}: pushed={pushed} pulled={pulled} deferred={deferred}")
        _write_status(cfg, online=True, pushed=pushed, pulled=pulled, deferred=deferred)
        return {"pushed": pushed, "pulled": pulled, "deferred": deferred}
    finally:
        shadow.close()


def _write_status(cfg, online, pushed, pulled, deferred):
    """Drop a small status file Arkeo reads to show a live sync indicator."""
    staging = synclib.expand(cfg.get("staging_dir") or os.getcwd())
    os.makedirs(staging, exist_ok=True)
    path = os.path.join(staging, "sync_status.json")
    prev = {}
    if os.path.isfile(path):
        try:
            with open(path, encoding="utf-8") as fh:
                prev = json.load(fh)
        except Exception:
            prev = {}
    now = synclib.now_iso()
    succeeded = online and deferred == 0
    status = {
        "instance_id": cfg.get("instance_id"),
        "central_url": cfg.get("central_url"),
        "online": bool(online),
        "last_attempt": now,
        "last_success": now if succeeded else prev.get("last_success"),
        "pushed": pushed, "pulled": pulled, "deferred": deferred,
    }
    try:
        with open(path, "w", encoding="utf-8") as fh:
            json.dump(status, fh)
    except OSError:
        pass


def main():
    ap = argparse.ArgumentParser(description="Arkeo sync client")
    ap.add_argument("--config", required=True)
    ap.add_argument("--once", action="store_true")
    args = ap.parse_args()
    cfg = synclib.load_config_raw(args.config)
    if args.once:
        run_cycle(cfg)
        return
    interval = int(cfg.get("poll_interval_seconds", 15))
    print(f"Arkeo sync client: every {interval}s. Ctrl+C to stop.")
    while True:
        try:
            run_cycle(cfg)
        except Exception as e:
            print(f"[ERROR] {e}", file=sys.stderr)
        time.sleep(interval)


if __name__ == "__main__":
    main()
