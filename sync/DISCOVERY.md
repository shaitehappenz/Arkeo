# Phase 0 — Discovery (Arkeo Document Vault)

This is **authoritative**, not speculative: the target app is Arkeo, whose storage
layout and schema are known exactly. All three instances run the same build, so
the format is identical on each; only the data (and the local integer IDs) differ.

## 1. Local data store location (per instance)

| Item | Path |
|---|---|
| Records database | `%APPDATA%\Arkeo\arkeo.db` (Windows) → `C:\Users\<user>\AppData\Roaming\Arkeo\arkeo.db` |
| WAL / shared-memory sidecars | `arkeo.db-wal`, `arkeo.db-shm` (same folder) |
| Scanned PDFs | Configurable **archive folder**; default `%APPDATA%\Arkeo\Archive`. The exact path is stored in the DB: `SELECT value FROM settings WHERE key='archive_folder'` (empty = default). |
| Secrets | Gmail App Password lives in the **OS keychain**, NOT in the DB. Nothing secret to sync. |

PDF filenames: `<yyyymmdd>-<uuid>.pdf`, globally unique by construction (UUID v4).

## 2. Format

- **SQLite** (rusqlite, "bundled" SQLite). This is the ideal case from the spec — no ODBC, no flat-file parsing, no proprietary fallback needed.
- `PRAGMA journal_mode = WAL`, `PRAGMA foreign_keys = ON`, `PRAGMA busy_timeout = 5000` are set by the app on every connection.

## 3. Schema (as of migration 7)

Primary synced table is **`documents`**. Everything else is reference/support data.

```
users(id INTEGER PK AUTOINCREMENT, username TEXT UNIQUE, password_hash, role CHECK(SuperAdmin|Admin|Encoder),
      is_active, force_pw_change, created_at)
documents(id INTEGER PK AUTOINCREMENT, file_path, document_type, sender, office DEFAULT '',
      date_received, scanned_by → users(id), scanned_at, status CHECK(Received|Pending|'For Approval'|Released|Returned),
      page_count DEFAULT 1, archived DEFAULT 0, archived_at, remarks, updated_at, owner_email)
status_history(id PK, document_id → documents(id) ON DELETE CASCADE, old_status, new_status, changed_by → users(id), changed_at)
audit_log(id PK, user_id → users(id), action, target, details, created_at)
settings(key TEXT PK, value TEXT)
notifications_log(id PK, document_id → documents(id) ON DELETE SET NULL, type, recipient, status, sent_at, error, subject, body)
offices(id PK, name TEXT UNIQUE, is_active, created_at)
budgets(id PK, title, description, initial_amount, created_by → users(id), created_at, updated_at)
budget_transactions(id PK, budget_id → budgets(id) ON DELETE CASCADE, kind CHECK(SUPPLEMENT|DEDUCTION), amount,
      particulars, reference, created_by → users(id), created_at, txn_date, payee, category)
schema_version(version INTEGER PK, applied_at)
```

### Change-tracking columns
- `documents.updated_at` — **ISO-8601 UTC text (RFC3339)**, updated on every status change / archive / edit. Usable directly as the "changed since" cursor; no shadow timestamp needed.
- `documents.scanned_at` — RFC3339, set at creation, immutable.
- `date_received` — `YYYY-MM-DD`.
- Integer `rowid`/`id` also available as a monotonic insert cursor.

## 4. Locking behaviour
- Because of **WAL**, the app does **not** hold a long exclusive lock during normal use: readers never block, and writers hold only a brief lock. With `busy_timeout=5000` an external writer waits rather than failing.
- The app is **not always running** (desktop app, launched on demand), so most of the time the DB is fully free.
- Safe daemon rule: open with the same pragmas (`WAL`, `busy_timeout`), do writes in short transactions, and treat `SQLITE_BUSY` as "defer to next cycle."

## 5. Deletion model (important)
- Arkeo has **no soft-delete column and no trash table.** `delete_document` performs a hard `DELETE` (SuperAdmin only) and cascades `status_history`.
- Therefore "propagate deletes as soft deletes" must live in the **central store**, not the app DB. Pulling a delete into a live instance would mean a destructive hard-delete — see Decision 2 below.

---

## FINDINGS THAT CORRECT THE GENERIC SPEC (must resolve before building the daemon)

These are specific to Arkeo and are not optional — the spec's "upsert by the app's
primary key" step will corrupt data here if taken literally.

### F1 — Per-instance AUTOINCREMENT IDs are NOT global keys
`documents.id` is a local autoincrement. Instance 1's `id=5` and Instance 2's `id=5`
are **different real documents**. "Upsert by primary key" on pull would overwrite
unrelated records. **Fix:** identify a document by a natural/logical key and remap
IDs on write-back. Best logical identity for a scanned doc = **SHA-256 of its PDF**
(already needed for CloudGate dedup), recorded in `id_map` + a daemon-side shadow DB.
Fallback natural key when a file is missing: `(scanned_at, document_type, owner_email)`.

### F2 — Foreign keys (`scanned_by`, `created_by`) are per-instance user IDs
A document from Instance 2 with `scanned_by=3` must not be written into Instance 1
as `scanned_by=3` (that's a different or nonexistent user). **Fix:** map users by the
**UNIQUE `username`** across instances. On write-back, resolve the remote actor's
username to the local `users.id`, inserting a placeholder user if absent. The same
applies to `budgets.created_by` and transaction actors if those tables are synced.

### F3 — `file_path` is a local absolute path; there is no `doc_file_hash` column
The spec says "store only the CloudGate reference in the records DB." Doing that in
Arkeo would rewrite `file_path` and **break the app's in-app viewer / open command**,
which expect a real local file. **Fix:** never rewrite `file_path` in a live instance.
Keep the hash→CloudGate mapping **only in the central store's `doc_manifest`**. Each
instance keeps its own local copy of the PDF; CloudGate is the shared/importable copy.

### F4 — CHECK constraints must be satisfied on write-back
`documents.status` and `budget_transactions.kind` have CHECK constraints. Any synced
payload must use the exact allowed values (they're identical across instances since
it's the same build, so this holds — just must not be "fixed up" into other strings).

### F5 — Scope of sync
The real-world shared data is **`documents`** (+ the PDFs). `users`, `offices`, and
`settings` are mostly local/administrative. Recommended default: sync **`documents`
only** (with user-mapping for `scanned_by`), and treat `offices` as a secondary
reference sync (dedup by the UNIQUE `name`). Budgets are per-office financial data —
sync only if you confirm all three instances share one office's budget. (Decision 3.)

---

## DECISIONS NEEDED (blocking Phase 2+)

1. **CloudGate reality.** "CloudGate" is not a storage product I can verify. Its upload
   mechanism (REST API? desktop sync-folder client? WebDAV/S3-compatible?) must be
   confirmed. Until then the uploader ships **pluggable with a safe stub** (writes a
   `pending_upload` list + copies to a local staging dir) so nothing is lost.
   → *What is CloudGate concretely (URL / API docs / CLI / sync folder)?*

2. **Write-back vs. read-only mirror.** Two safe models:
   - **(A) Full two-way sync** — the daemon writes other instances' documents into each
     local Arkeo DB (with F1/F2 ID+user remapping), so every machine's Arkeo UI shows
     all three instances' documents. Most powerful; also the most invasive and the only
     one that can damage a live DB if a write races. Deletes are **logged, not applied**
     (never auto hard-delete a live instance).
   - **(B) Central mirror only** — daemons only **push** to the central store; the central
     store is the single source of truth and the import source. The three apps keep
     showing only their own local records. Zero write-back risk; the "see each other's
     records" requirement is met via a small read-only viewer against the central store
     instead of inside each app.
   → *Which model?* (B is the safe default and still satisfies the import-bundle goal;
   A satisfies "each instance sees the others" but needs careful ID remapping.)

3. **Which tables to sync:** `documents` only (recommended), or also `offices` / `budgets`?

Recommended defaults if you just say "go": CloudGate = pluggable stub + staging folder;
Model = **A (two-way)** with SHA-256 logical IDs, username-based user mapping, and
deletes logged-not-applied; sync `documents` + `offices`, not `budgets`.
