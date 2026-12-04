"""Shared helpers for the Arkeo near-live sync layer.

Pure stdlib (sqlite3, hashlib, json, os, time). Imported by sync_daemon.py,
doc_uploader.py and build_import_bundle.py.
"""
from __future__ import annotations

import hashlib
import json
import os
import socket
import sqlite3
import time
import uuid
from datetime import datetime, timezone

SCHEMA_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "schema.sql")


# --- paths / time ---------------------------------------------------------

def expand(path: str) -> str:
    """Expand %VARS%, $VARS and ~ in a path."""
    if not path:
        return path
    return os.path.expanduser(os.path.expandvars(path))


def now_iso() -> str:
    """RFC3339 UTC, matching Arkeo's own timestamp format."""
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


def new_batch_id() -> str:
    return uuid.uuid4().hex


def resolve_instance_id(cfg: dict) -> str:
    """Return a stable, unique id for THIS machine's Arkeo instance.

    The number of instances is never hard-coded. If the config sets an explicit
    instance_id (e.g. "1"), it is used as-is. If it is blank or "auto", we
    self-assign a stable id derived from the hostname plus a random suffix and
    persist it in the staging dir, so:
      - you can deploy the SAME config.json to every machine (no hand-editing),
      - each machine keeps the same id across restarts,
      - adding a 4th/5th machine Just Works (it self-registers on first run),
      - removing a machine changes nothing for the others.
    One machine = one Arkeo install = one arkeo.db = one instance, so a
    per-machine persisted id is exactly the right unit.
    """
    iid = str(cfg.get("instance_id", "") or "").strip()
    if iid and iid.lower() != "auto":
        return iid
    staging = cfg.get("staging_dir") or os.getcwd()
    os.makedirs(staging, exist_ok=True)
    marker = os.path.join(staging, "instance_id")
    if os.path.isfile(marker):
        with open(marker, "r", encoding="utf-8") as fh:
            saved = fh.read().strip()
        if saved:
            return saved
    host = socket.gethostname() or "arkeo"
    safe = "".join(ch for ch in host if ch.isalnum() or ch in "-_") or "arkeo"
    new_id = f"{safe}-{uuid.uuid4().hex[:8]}"
    with open(marker, "w", encoding="utf-8") as fh:
        fh.write(new_id)
    return new_id


# --- config ---------------------------------------------------------------

def load_config(path: str) -> dict:
    # utf-8-sig tolerates a UTF-8 BOM, which Windows editors (Notepad, some
    # PowerShell writes) prepend and plain json.load would choke on.
    with open(path, "r", encoding="utf-8-sig") as fh:
        cfg = json.load(fh)
    cfg["app_db_path"] = expand(cfg["app_db_path"])
    cfg["central_db_path"] = expand(cfg["central_db_path"])
    cfg["staging_dir"] = expand(cfg.get("staging_dir", ""))
    if cfg.get("archive_folder"):
        cfg["archive_folder"] = expand(cfg["archive_folder"])
    # Resolve the per-machine identity up front so every entry point agrees.
    cfg["instance_id"] = resolve_instance_id(cfg)
    return cfg


def load_config_raw(path: str) -> dict:
    """Config loader for the HTTP sync client (central is a URL, not a file).
    Expands local paths and resolves the per-machine instance id."""
    with open(path, "r", encoding="utf-8-sig") as fh:
        cfg = json.load(fh)
    cfg["app_db_path"] = expand(cfg["app_db_path"])
    cfg["staging_dir"] = expand(cfg.get("staging_dir", ""))
    if cfg.get("archive_folder"):
        cfg["archive_folder"] = expand(cfg["archive_folder"])
    cfg["instance_id"] = resolve_instance_id(cfg)
    return cfg


# --- sqlite ----------------------------------------------------------------

def connect(db_path: str, readonly: bool = False) -> sqlite3.Connection:
    """Open a SQLite connection with Arkeo-compatible pragmas.

    readonly opens in immutable-free read-only URI mode so we never take a write
    lock on the live app DB during a push.
    """
    if readonly:
        conn = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True, timeout=5.0)
    else:
        conn = sqlite3.connect(db_path, timeout=5.0)
        conn.execute("PRAGMA journal_mode = WAL")
        conn.execute("PRAGMA foreign_keys = ON")
    conn.execute("PRAGMA busy_timeout = 5000")
    conn.row_factory = sqlite3.Row
    return conn


def app_write_available(db_path: str) -> bool:
    """Best-effort: can we take a write lock right now (app not holding one)?

    Tries BEGIN IMMEDIATE and rolls back. Returns False on SQLITE_BUSY so the
    caller can DEFER rather than ever force-writing into a locked app DB.
    """
    try:
        conn = sqlite3.connect(db_path, timeout=0.5)
        try:
            conn.execute("PRAGMA busy_timeout = 500")
            conn.execute("BEGIN IMMEDIATE")
            conn.execute("ROLLBACK")
            return True
        finally:
            conn.close()
    except sqlite3.OperationalError:
        return False


def init_central(central_db_path: str) -> sqlite3.Connection:
    """Create the central store from schema.sql if needed; return a connection."""
    folder = os.path.dirname(central_db_path)
    if folder:
        os.makedirs(folder, exist_ok=True)
    conn = connect(central_db_path)
    with open(SCHEMA_FILE, "r", encoding="utf-8") as fh:
        conn.executescript(fh.read())
    conn.commit()
    return conn


# --- hashing / logical identity -------------------------------------------

def sha256_file(path: str) -> str | None:
    try:
        h = hashlib.sha256()
        with open(path, "rb") as fh:
            for chunk in iter(lambda: fh.read(1024 * 1024), b""):
                h.update(chunk)
        return h.hexdigest()
    except OSError:
        return None


def logical_id_for_document(row: dict, archive_folder: str) -> tuple[str, str | None]:
    """Return (logical_id, doc_file_hash) for a documents row.

    Logical identity of a scanned document is the SHA-256 of its PDF when the
    file is readable. If the file is missing, fall back to a deterministic hash
    of a natural key so the record still has a stable cross-instance identity.
    """
    file_path = row.get("file_path") or ""
    resolved = file_path
    if file_path and not os.path.isabs(file_path) and archive_folder:
        resolved = os.path.join(archive_folder, file_path)
    file_hash = sha256_file(resolved) if resolved else None
    if file_hash:
        return file_hash, file_hash
    natural = "|".join(
        str(row.get(k, "")) for k in ("scanned_at", "document_type", "owner_email", "date_received")
    )
    return "nat:" + hashlib.sha256(natural.encode("utf-8")).hexdigest(), None


def resolved_file_path(row: dict, archive_folder: str) -> str:
    fp = row.get("file_path") or ""
    if fp and not os.path.isabs(fp) and archive_folder:
        return os.path.join(archive_folder, fp)
    return fp


# --- app settings ----------------------------------------------------------

def read_archive_folder(app_db_path: str, configured: str | None) -> str:
    """Prefer the configured archive folder; otherwise read it from the app's
    settings table, falling back to the app default."""
    if configured:
        return configured
    try:
        conn = connect(app_db_path, readonly=True)
        try:
            cur = conn.execute("SELECT value FROM settings WHERE key='archive_folder'")
            row = cur.fetchone()
            if row and row[0]:
                return expand(row[0])
        finally:
            conn.close()
    except sqlite3.Error:
        pass
    return expand(os.path.join("%APPDATA%", "Arkeo", "Archive"))
