"""Phase 2 — Per-instance sync daemon for Arkeo.

Each cycle:
  PUSH  (always, read-only on the live app DB): send this instance's new/changed/
         deleted rows up to the central store. Idempotent: unchanged rows are
         not re-written, so running a cycle twice creates no duplicates.
  PULL  (only if enable_writeback): write OTHER instances' rows into this live app
         DB, remapping per-instance IDs and user FKs, with loop prevention via a
         local shadow DB. Deletes are LOGGED, never applied as hard deletes.
         Skipped (deferred) whenever the Arkeo app holds a write lock.

Usage:
  python sync_daemon.py --config config.json --once      # one cycle (for Task Scheduler/cron)
  python sync_daemon.py --config config.json             # loop every poll_interval_seconds
"""
from __future__ import annotations

import argparse
import json
import os
import sqlite3
import sys
import time

import synclib
import doc_uploader

TABLE_SPECS = {
    "documents": {
        "user_fk": "scanned_by",
        "user_fk_name": "_scanned_by_username",
        "has_file": True,
        "conflict_fields": ["status", "owner_email", "remarks", "document_type", "office"],
    },
    "offices": {
        "user_fk": None,
        "user_fk_name": None,
        "has_file": False,
        "conflict_fields": ["is_active"],
        "natural_unique": "name",
    },
}


# --- local shadow DB (loop prevention; never touches the app or central DB) ---

def open_shadow(cfg: dict) -> sqlite3.Connection:
    staging = cfg.get("staging_dir") or os.getcwd()
    os.makedirs(staging, exist_ok=True)
    conn = sqlite3.connect(os.path.join(staging, "sync_shadow.db"), timeout=5.0)
    conn.execute(
        """CREATE TABLE IF NOT EXISTS mirrored (
               source_table TEXT NOT NULL,
               local_rowid  INTEGER NOT NULL,
               logical_id   TEXT NOT NULL,
               PRIMARY KEY (source_table, local_rowid))"""
    )
    conn.commit()
    return conn


def is_mirrored(shadow, table, rowid) -> bool:
    return shadow.execute(
        "SELECT 1 FROM mirrored WHERE source_table=? AND local_rowid=?", (table, rowid)
    ).fetchone() is not None


def mirror_lookup(shadow, table, logical):
    row = shadow.execute(
        "SELECT local_rowid FROM mirrored WHERE source_table=? AND logical_id=?", (table, logical)
    ).fetchone()
    return row[0] if row else None


def mirror_mark(shadow, table, rowid, logical):
    shadow.execute(
        "INSERT OR REPLACE INTO mirrored (source_table, local_rowid, logical_id) VALUES (?,?,?)",
        (table, rowid, logical),
    )
    shadow.commit()


# --- logical identity ---

def logical_for(table, row, archive):
    if table == "documents":
        return synclib.logical_id_for_document(row, archive)
    if table == "offices":
        return "office:" + str(row.get("name", "")).strip().lower(), None
    import hashlib
    natural = "|".join(f"{k}={row.get(k,'')}" for k in sorted(row.keys()) if k != "id")
    return table + ":" + hashlib.sha256(natural.encode()).hexdigest(), None


# --- PUSH ---

def push_table(app_ro, central, shadow, cfg, table, archive, batch_id):
    spec = TABLE_SPECS[table]
    me = cfg["instance_id"]
    pushed = 0

    # Preload username for the user FK (so pull can remap by username, not id).
    user_names = {}
    if spec["user_fk"]:
        for u in app_ro.execute("SELECT id, username FROM users"):
            user_names[u["id"]] = u["username"]

    local_ids = set()
    for row in app_ro.execute(f"SELECT * FROM {table}"):
        d = dict(row)
        rowid = d["id"]
        local_ids.add(rowid)
        if is_mirrored(shadow, table, rowid):
            continue  # pulled-in mirror of another instance; don't re-emit as ours

        if spec["user_fk"]:
            d[spec["user_fk_name"]] = user_names.get(d.get(spec["user_fk"]))

        logical, file_hash = logical_for(table, d, archive)
        payload = json.dumps(d, sort_keys=True, default=str)

        existing = central.execute(
            "SELECT payload_json, deleted FROM sync_records "
            "WHERE source_instance=? AND source_table=? AND source_rowid=?",
            (me, table, rowid),
        ).fetchone()

        if existing is None:
            central.execute(
                """INSERT INTO sync_records (source_instance, source_table, source_rowid,
                       logical_id, payload_json, doc_file_hash, central_updated_at, deleted, sync_batch_id)
                   VALUES (?,?,?,?,?,?,?,0,?)""",
                (me, table, rowid, logical, payload, file_hash, synclib.now_iso(), batch_id),
            )
            central.execute(
                "INSERT OR REPLACE INTO id_map (logical_id, source_instance, source_table, source_rowid) "
                "VALUES (?,?,?,?)", (logical, me, table, rowid),
            )
            pushed += 1
            _maybe_upload(central, cfg, spec, d, rowid, archive)
            _detect_conflict(central, cfg, table, logical, d, me)
        elif existing["payload_json"] != payload or existing["deleted"] == 1:
            central.execute(
                "UPDATE sync_records SET payload_json=?, logical_id=?, doc_file_hash=?, "
                "central_updated_at=?, deleted=0, sync_batch_id=? "
                "WHERE source_instance=? AND source_table=? AND source_rowid=?",
                (payload, logical, file_hash, synclib.now_iso(), batch_id, me, table, rowid),
            )
            pushed += 1
            _maybe_upload(central, cfg, spec, d, rowid, archive)
            _detect_conflict(central, cfg, table, logical, d, me)
        # else: unchanged -> skip (keeps cycles idempotent)

    # Soft-delete detection: rows we previously pushed that no longer exist locally.
    for r in central.execute(
        "SELECT source_rowid FROM sync_records WHERE source_instance=? AND source_table=? AND deleted=0",
        (me, table),
    ).fetchall():
        if r["source_rowid"] not in local_ids:
            central.execute(
                "UPDATE sync_records SET deleted=1, central_updated_at=? "
                "WHERE source_instance=? AND source_table=? AND source_rowid=?",
                (synclib.now_iso(), me, table, r["source_rowid"]),
            )
            pushed += 1

    central.commit()
    return pushed


def _maybe_upload(central, cfg, spec, row, rowid, archive):
    if not spec["has_file"]:
        return
    path = synclib.resolved_file_path(row, archive)
    if path and os.path.isfile(path):
        try:
            doc_uploader.upload_to_cloudgate(central, cfg, path, rowid)
        except Exception as e:  # uploader must never break the records sync
            print(f"[UPLOAD] {rowid}: {e}")


def _detect_conflict(central, cfg, table, logical, row, me):
    fields = TABLE_SPECS[table]["conflict_fields"]
    for o in central.execute(
        "SELECT source_instance, payload_json FROM sync_records "
        "WHERE logical_id=? AND source_instance!=? AND source_table=? AND deleted=0",
        (logical, me, table),
    ).fetchall():
        op = json.loads(o["payload_json"])
        for f in fields:
            a, b = str(row.get(f, "")), str(op.get(f, ""))
            if a != b:
                dup = central.execute(
                    "SELECT 1 FROM conflicts WHERE logical_id=? AND field_name=? AND resolution IS NULL",
                    (logical, f),
                ).fetchone()
                if not dup:
                    central.execute(
                        """INSERT INTO conflicts (logical_id, field_name, value_a, value_b,
                               source_a, source_b, flagged_at, resolution)
                           VALUES (?,?,?,?,?,?,?,NULL)""",
                        (logical, f, a, b, me, o["source_instance"], synclib.now_iso()),
                    )


# --- PULL (write-back, gated) ---

def ensure_local_user(appconn, username):
    if not username:
        username = "synced"
    row = appconn.execute("SELECT id FROM users WHERE username=?", (username,)).fetchone()
    if row:
        return row["id"]
    appconn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at) "
        "VALUES (?,?,?,0,0,?)",
        (username, "x-synced-placeholder", "Receiving", synclib.now_iso()),
    )
    return appconn.execute("SELECT id FROM users WHERE username=?", (username,)).fetchone()["id"]


def pull_table(central, shadow, cfg, table, batch_id):
    me = cfg["instance_id"]
    state = central.execute(
        "SELECT last_pulled_at FROM sync_state WHERE instance_id=? AND source_table=?", (me, table)
    ).fetchone()
    last_pulled = state["last_pulled_at"] if state else "1970-01-01T00:00:00Z"

    rows = central.execute(
        "SELECT * FROM sync_records WHERE source_table=? AND source_instance!=? AND central_updated_at>? "
        "ORDER BY central_updated_at",
        (table, me, last_pulled),
    ).fetchall()
    if not rows:
        return 0, 0, last_pulled

    # Latest per logical_id = last-writer-wins.
    latest = {}
    newest_seen = last_pulled
    for r in rows:
        latest[r["logical_id"]] = r
        if r["central_updated_at"] > newest_seen:
            newest_seen = r["central_updated_at"]

    if not synclib.app_write_available(cfg["app_db_path"]):
        # App is running / DB locked: defer. Do NOT advance the cursor.
        return 0, len(latest), last_pulled

    appconn = synclib.connect(cfg["app_db_path"])
    valid_cols = {c[1] for c in appconn.execute(f"PRAGMA table_info({table})").fetchall()}
    spec = TABLE_SPECS[table]
    applied = 0
    try:
        for logical, rec in latest.items():
            payload = json.loads(rec["payload_json"])
            if rec["deleted"] == 1:
                # Never hard-delete a live instance; log only.
                central.execute(
                    """INSERT INTO conflicts (logical_id, field_name, value_a, value_b,
                           source_a, source_b, flagged_at, resolution)
                       VALUES (?, 'DELETE', 'remote deleted', 'local kept', ?, ?, ?,
                           'logged: delete not auto-applied')""",
                    (logical, rec["source_instance"], me, synclib.now_iso()),
                )
                continue

            data = {k: v for k, v in payload.items() if k in valid_cols and k != "id"}
            if spec["user_fk"]:
                uid = ensure_local_user(appconn, payload.get(spec["user_fk_name"]))
                data[spec["user_fk"]] = uid

            if cfg.get("writeback_dry_run", True):
                applied += 1
                continue

            if table == "offices" and spec.get("natural_unique"):
                cols = ",".join(data.keys())
                ph = ",".join("?" for _ in data)
                appconn.execute(
                    f"INSERT INTO offices ({cols}) VALUES ({ph}) "
                    f"ON CONFLICT(name) DO UPDATE SET is_active=excluded.is_active",
                    list(data.values()),
                )
            else:
                local_rowid = mirror_lookup(shadow, table, logical)
                if local_rowid is not None:
                    sets = ",".join(f"{k}=?" for k in data)
                    appconn.execute(
                        f"UPDATE {table} SET {sets} WHERE id=?",
                        list(data.values()) + [local_rowid],
                    )
                else:
                    cols = ",".join(data.keys())
                    ph = ",".join("?" for _ in data)
                    cur = appconn.execute(f"INSERT INTO {table} ({cols}) VALUES ({ph})", list(data.values()))
                    mirror_mark(shadow, table, cur.lastrowid, logical)
            applied += 1
        appconn.commit()
    finally:
        appconn.close()

    # Advance the pull cursor only after a successful (non-deferred) write pass.
    central.execute(
        "INSERT INTO sync_state (instance_id, source_table, last_pulled_at, last_synced_at) "
        "VALUES (?,?,?,?) ON CONFLICT(instance_id, source_table) "
        "DO UPDATE SET last_pulled_at=excluded.last_pulled_at, last_synced_at=excluded.last_synced_at",
        (me, table, newest_seen, synclib.now_iso()),
    )
    central.commit()
    return applied, 0, newest_seen


# --- cycle ---

def run_cycle(cfg):
    me = cfg["instance_id"] = synclib.resolve_instance_id(cfg)
    batch_id = synclib.new_batch_id()
    archive = synclib.read_archive_folder(cfg["app_db_path"], cfg.get("archive_folder"))
    central = synclib.init_central(cfg["central_db_path"])
    shadow = open_shadow(cfg)
    pushed = pulled = deferred = 0
    try:
        app_ro = synclib.connect(cfg["app_db_path"], readonly=True)
        try:
            for table in cfg["tables"]:
                pushed += push_table(app_ro, central, shadow, cfg, table, archive, batch_id)
        finally:
            app_ro.close()

        if cfg.get("enable_writeback"):
            for table in cfg["tables"]:
                applied, defr, _ = pull_table(central, shadow, cfg, table, batch_id)
                pulled += applied
                deferred += defr

        conflicts = central.execute(
            "SELECT COUNT(*) FROM conflicts WHERE resolution IS NULL"
        ).fetchone()[0]
        central.execute(
            "INSERT INTO sync_log (batch_id, instance_id, pushed, pulled, conflicts, deferred, run_at) "
            "VALUES (?,?,?,?,?,?,?)",
            (batch_id, me, pushed, pulled, conflicts, deferred, synclib.now_iso()),
        )
        central.commit()
        print(f"[{synclib.now_iso()}] instance {me}: pushed={pushed} pulled={pulled} "
              f"deferred={deferred} open_conflicts={conflicts}")
    finally:
        shadow.close()
        central.close()
    return {"pushed": pushed, "pulled": pulled, "deferred": deferred}


def print_status(cfg):
    """Show how many instances have actually reported in, without assuming a
    count. Answers 'is this really three machines?' from real data."""
    me = synclib.resolve_instance_id(cfg)
    central = synclib.init_central(cfg["central_db_path"])
    try:
        print(f"This machine's instance id: {me}")
        rows = central.execute(
            "SELECT source_instance, "
            "       SUM(CASE WHEN deleted=0 THEN 1 ELSE 0 END) AS live, "
            "       SUM(deleted) AS deleted "
            "FROM sync_records GROUP BY source_instance ORDER BY source_instance"
        ).fetchall()
        print(f"Instances seen in the central store: {len(rows)}")
        for r in rows:
            last = central.execute(
                "SELECT run_at, pushed, pulled FROM sync_log WHERE instance_id=? "
                "ORDER BY run_at DESC LIMIT 1", (r["source_instance"],)
            ).fetchone()
            seen = last["run_at"] if last else "—"
            mark = "  (this machine)" if r["source_instance"] == me else ""
            print(f"  - {r['source_instance']}: {r['live']} live, {r['deleted']} deleted"
                  f"  | last cycle {seen}{mark}")
        open_conf = central.execute(
            "SELECT COUNT(*) FROM conflicts WHERE resolution IS NULL"
        ).fetchone()[0]
        print(f"Open conflicts awaiting review: {open_conf}")
    finally:
        central.close()


def main():
    ap = argparse.ArgumentParser(description="Arkeo sync daemon")
    ap.add_argument("--config", required=True)
    ap.add_argument("--once", action="store_true", help="run a single cycle and exit")
    ap.add_argument("--status", action="store_true",
                    help="show how many instances are syncing and this machine's id, then exit")
    args = ap.parse_args()
    cfg = synclib.load_config(args.config)

    if args.status:
        print_status(cfg)
        return
    if args.once:
        run_cycle(cfg)
        return
    interval = int(cfg.get("poll_interval_seconds", 15))
    print(f"Arkeo sync daemon: instance {cfg['instance_id']}, every {interval}s. Ctrl+C to stop.")
    while True:
        try:
            run_cycle(cfg)
        except Exception as e:  # keep the loop alive across transient errors
            print(f"[ERROR] cycle failed: {e}", file=sys.stderr)
        time.sleep(interval)


if __name__ == "__main__":
    main()
