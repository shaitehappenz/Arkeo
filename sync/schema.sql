-- Phase 1 — Central store schema (single always-on SQLite node).
-- The central store is the single source of truth and the future import source.
-- It is NEVER placed on CloudGate (concurrent access would corrupt it).

PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

-- One row per (instance, table, local rowid). payload_json is the full app row.
-- central_updated_at is assigned authoritatively on write (not trusted from the client).
CREATE TABLE IF NOT EXISTS sync_records (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    source_instance    TEXT NOT NULL,              -- stable per-machine id (auto-assigned; any number of instances)
    source_table       TEXT NOT NULL,              -- e.g. "documents"
    source_rowid       INTEGER NOT NULL,           -- the app's local autoincrement id
    logical_id         TEXT,                        -- natural key (e.g. PDF SHA-256) linking cross-instance duplicates
    payload_json       TEXT NOT NULL,
    doc_file_hash      TEXT,                        -- SHA-256 of the referenced PDF, if any
    central_updated_at TEXT NOT NULL,               -- RFC3339 UTC, assigned on the central side
    deleted            INTEGER NOT NULL DEFAULT 0,  -- soft delete (0/1); never a hard delete here
    sync_batch_id      TEXT NOT NULL,
    UNIQUE (source_instance, source_table, source_rowid)
);
CREATE INDEX IF NOT EXISTS idx_sync_records_updated ON sync_records(central_updated_at);
CREATE INDEX IF NOT EXISTS idx_sync_records_logical ON sync_records(logical_id);
CREATE INDEX IF NOT EXISTS idx_sync_records_table ON sync_records(source_table);

-- Maps cross-instance duplicates of the same real-world document to one logical id.
CREATE TABLE IF NOT EXISTS id_map (
    logical_id      TEXT NOT NULL,
    source_instance TEXT NOT NULL,
    source_table    TEXT NOT NULL,
    source_rowid    INTEGER NOT NULL,
    PRIMARY KEY (source_instance, source_table, source_rowid)
);
CREATE INDEX IF NOT EXISTS idx_id_map_logical ON id_map(logical_id);

-- Field-level conflicts flagged for HUMAN review (never auto-resolved silently).
CREATE TABLE IF NOT EXISTS conflicts (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    logical_id  TEXT,
    field_name  TEXT,
    value_a     TEXT,
    value_b     TEXT,
    source_a    TEXT,
    source_b    TEXT,
    flagged_at  TEXT NOT NULL,
    resolution  TEXT                                -- NULL until a human resolves it
);

-- Per-instance, per-table push/pull cursors.
CREATE TABLE IF NOT EXISTS sync_state (
    instance_id       TEXT NOT NULL,
    source_table      TEXT NOT NULL,
    last_synced_rowid INTEGER NOT NULL DEFAULT 0,   -- highest local rowid pushed
    last_pulled_at    TEXT NOT NULL DEFAULT '1970-01-01T00:00:00Z',
    last_synced_at    TEXT,
    PRIMARY KEY (instance_id, source_table)
);

-- One row per daemon cycle, for observability.
CREATE TABLE IF NOT EXISTS sync_log (
    batch_id   TEXT PRIMARY KEY,
    instance_id TEXT NOT NULL,
    pushed     INTEGER NOT NULL DEFAULT 0,
    pulled     INTEGER NOT NULL DEFAULT 0,
    conflicts  INTEGER NOT NULL DEFAULT 0,
    deferred   INTEGER NOT NULL DEFAULT 0,          -- writes skipped due to a locked app DB
    run_at     TEXT NOT NULL
);

-- Mirrors CloudGate: content-addressed scanned documents.
CREATE TABLE IF NOT EXISTS doc_manifest (
    hash            TEXT PRIMARY KEY,               -- SHA-256
    cloudgate_path  TEXT,                            -- NULL while pending upload
    size            INTEGER NOT NULL,
    ext             TEXT,
    uploaded_at     TEXT,                            -- NULL while pending
    source_instance TEXT,
    source_rowid    INTEGER,
    pending         INTEGER NOT NULL DEFAULT 1       -- 1 until a confirmed CloudGate upload
);

-- Running total of bytes uploaded, for the 100GB capacity monitor.
CREATE TABLE IF NOT EXISTS storage_usage (
    id               INTEGER PRIMARY KEY CHECK (id = 1),
    total_bytes      INTEGER NOT NULL DEFAULT 0,
    updated_at       TEXT
);
INSERT OR IGNORE INTO storage_usage (id, total_bytes, updated_at)
VALUES (1, 0, '1970-01-01T00:00:00Z');
