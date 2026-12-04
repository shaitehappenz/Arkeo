# Arkeo near-live sync layer

A standalone Python 3 layer that keeps a set of Arkeo desktop instances in step
through a single always-on central SQLite store, stages scanned PDFs into a
content-addressed document vault (CloudGate), and can emit a portable bundle for
a future central server to import in one pass.

**The number of instances is not fixed.** It works for one machine or many and
auto-adjusts as machines are added or removed — three is just the current
expectation, not a hard limit. Each machine self-assigns a stable identity, so
you deploy the *same* config everywhere and nothing needs renumbering.

It is **separate from the Arkeo app**: it never ships inside the Tauri build and
reads the app's SQLite DB from the outside. The app does not need to know it
exists.

- Pure standard library (`sqlite3`, `hashlib`, `json`). No pip install needed
  unless you use CloudGate `http` mode (then `requests`).
- Python 3.9+ (developed and tested on 3.12).

## Design in one page

- **Central store is the source of truth.** One always-on SQLite file
  (`central.db`) holds every instance's rows plus the cross-instance links,
  conflicts, file manifest and capacity counter. The import bundle is cut from
  it. See `DISCOVERY.md` for the full rationale and `schema.sql` for the tables.
- **Instances are self-registering.** Set `instance_id: "auto"` (the default) and
  each machine assigns itself a stable id on first run (hostname + random suffix,
  persisted in `staging_dir`). The central store simply aggregates whatever
  instances report in — no count is declared anywhere. Run
  `python sync_daemon.py --config config.json --status` to see how many machines
  are actually syncing and which id is this one.
- **Logical identity = the PDF's SHA-256.** Arkeo gives each instance its own
  `AUTOINCREMENT` ids, so row id `42` means different documents on different
  machines. We never key on the local id across instances; we key on the hash of
  the scanned file (falling back to a natural-key hash when a file is missing).
  That is what makes dedup, conflict detection and idempotency correct.
- **Push is always safe.** Each instance reads its own live DB **read-only** and
  pushes new/changed/deleted rows up. It never takes a write lock on the app DB,
  so it can run while the app is open.
- **Write-back is optional and gated.** Writing *other* instances' documents
  *into* a machine's live Arkeo DB (so all three look identical) is powerful but
  invasive. It is **off by default** and, when enabled, only runs while the app
  is closed, remaps user foreign keys by username, and logs deletes instead of
  applying them. See [Write-back safety](#write-back-safety).
- **Deletes are soft.** A document removed on one instance is marked
  `deleted=1` centrally (kept for audit), never hard-deleted elsewhere.
- **Conflicts are logged, never guessed.** When the same document carries
  different field values on two instances, a `conflicts` row is written for a
  human to resolve. Convergence uses last-writer-wins by the central timestamp,
  but the losing value is preserved in the conflict log.

## Files

| File | Phase | Purpose |
|------|-------|---------|
| `DISCOVERY.md` | 0 | Findings about Arkeo's schema and the five hard problems (F1–F5) and how each is handled. |
| `schema.sql` | 1 | Central store schema. |
| `synclib.py` | — | Shared helpers (paths, hashing, logical id, safe connections). |
| `sync_daemon.py` | 2 | Per-instance push/pull daemon. |
| `doc_uploader.py` | 3 | Content-addressed CloudGate uploader (pluggable). |
| `build_import_bundle.py` | 4 | Cuts a portable import bundle from the central store. |
| `config.example.json` | — | Template config; copy to `config.json` per machine. |
| `test_sync.py` | — | End-to-end acceptance harness (22 checks, all passing). |

## Setup

1. **Install Python 3** on each instance and the central machine (if separate).
   Verify: `python --version`.
2. **Pick the central location.** One machine hosts `central.db` on a local
   disk. The other instances reach it over a share. See
   [Where to put central.db](#where-to-put-centraldb).
3. **Configure.** Copy the template:
   ```powershell
   Copy-Item config.example.json config.json
   ```
   You can deploy the **same** `config.json` to every machine — with
   `instance_id: "auto"` each one self-assigns a unique, stable id, so there is
   nothing to renumber and no need to know the machine count ahead of time. Just
   point `central_db_path` at the shared `central.db`. Leave `archive_folder`
   blank to auto-read it from the app's own settings. (Set an explicit
   `instance_id` only if you prefer to name instances yourself.)
4. **Smoke-test one cycle:**
   ```powershell
   python sync_daemon.py --config config.json --once
   ```
   You should see a line like `instance 1: pushed=N pulled=0 deferred=0 ...` and
   a `central.db` appear at the configured path.

## Running

### One cycle (recommended: let the OS schedule it)

```powershell
python sync_daemon.py --config config.json --once
```

Run on a schedule with **Windows Task Scheduler** (per instance):

- Program/script: `python`
- Arguments: `C:\path\to\sync\sync_daemon.py --config C:\path\to\sync\config.json --once`
- Trigger: *Repeat task every 1 minute* (or your chosen interval), indefinitely.
- "Run whether user is logged on or not" if you want it headless.

Scheduling single `--once` runs is more robust than a long-lived loop: it
survives reboots, logs each run through Task Scheduler, and can't wedge.

### Continuous loop (for a quick console)

```powershell
python sync_daemon.py --config config.json
```

Loops every `poll_interval_seconds`. Ctrl+C to stop. Good for watching it live;
for production prefer the scheduled `--once` form.

### Check who's syncing

```powershell
python sync_daemon.py --config config.json --status
```

Prints this machine's id and every instance that has reported into the central
store, with live/deleted counts and last-cycle time. Use it to confirm how many
machines are actually participating (no count is assumed anywhere).

### Poll-interval tuning ("near-live")

`poll_interval_seconds` trades freshness for load.

- **10–15 s** feels near-live for a few scans per minute and is the default.
- A cycle only does work when something changed; an idle cycle is a couple of
  cheap read-only queries, so short intervals are fine for three desktops.
- If the central store is on a network share, don't go below ~5 s — you want
  each cycle to finish well inside the interval. Watch the `deferred` count: if
  write-back cycles are frequently deferred because the app is open, that is
  expected, not an error.

## CloudGate: the document vault

Scanned PDFs are stored by content hash so the same file is never stored twice.
The actual CloudGate product/API is **not assumed** — the uploader is pluggable
via `cloudgate.mode`:

- **`stub`** (default, safe): copies each file into `staging_dir` and records it
  in `pending_upload.tsv` and `doc_manifest` as `pending=1`. Nothing is ever
  lost; you wire the real transfer in later and the pending list tells you
  exactly what still needs to go up.
- **`folder`**: copies into a CloudGate desktop-sync folder
  (`cloudgate.sync_folder`) and marks it uploaded. Use this if CloudGate exposes
  a synced directory.
- **`http`**: `PUT`s to a confirmed CloudGate REST endpoint
  (`cloudgate.http_endpoint`, optional `http_token`). Requires `pip install
  requests`. Only use once you have verified the real endpoint contract.

Files land at a deterministic path: `/vault-docs/<instance>/<hh>/<sha256><ext>`.

### Capacity (the 100 GB tier)

Every newly stored (non-duplicate) file adds to `storage_usage.total_bytes`.
`capacity_warn_gb` (default 80) prints a warning; `capacity_gb` (default 100)
prints a critical line. Check usage any time:

```powershell
python -c "import synclib,doc_uploader,json; c=synclib.init_central(r'PATH\central.db'); print(json.dumps(doc_uploader.capacity_report(c),indent=2))"
```

Because storage is content-addressed, duplicates across instances cost nothing
extra — the same memo scanned on all three machines is one file on CloudGate.

## Building the import bundle (for the future server)

When the central Arkeo server is ready, cut a snapshot:

```powershell
python build_import_bundle.py --config config.json --out .\import_bundle
```

This **does not modify** anything. It writes a folder containing `central.db`
(full snapshot), `documents.json` (deduped live documents with provenance and
CloudGate refs), `doc_manifest.json`, `id_map.json`, `conflicts.json`,
`summary.json`, and `README_import.md` with step-by-step server ingestion notes.

**Server import, in short** (full detail in the bundle's own README):

1. Confirm every manifest file with `pending=0` is reachable in CloudGate;
   resolve `pending=1` files first.
2. Resolve `conflicts.json` with a human decision per row.
3. Import `documents.json` keyed on `logical_id` / `file_hash` (idempotent —
   insert-or-update, never trust the per-instance `rowid` as a primary key).
4. Map `_scanned_by_username` to a server user (create a placeholder if needed).
5. Soft-deleted documents are already excluded from the live list; full history
   including deletes stays in the bundled `central.db` for audit.

## Write-back safety

Write-back (Model A: make every instance's live DB hold all three instances'
documents) is **off by default**. Before turning it on, understand the tradeoffs:

- It is gated by two flags: `enable_writeback` and `writeback_dry_run`. With
  write-back on and `writeback_dry_run: true` (the shipped default), the daemon
  logs exactly what it *would* write without touching the app DB. Only set
  `writeback_dry_run: false` once the dry run looks right.
- Write-back **only runs when the Arkeo app is closed.** Each cycle probes for a
  write lock; if the app holds one, the pull is **deferred** (counted in the log)
  and the cursor does not advance — the app DB is never forced.
- User foreign keys are remapped by **username**, not numeric id. A pulled
  document's scanner is matched to a local user of the same name; if none
  exists, a **placeholder user is created inactive** (`is_active=0`, role
  Receiving) so it can't log in but history stays attributable.
- **`file_path` is never rewritten** in the live DB — doing so would break the
  app's built-in PDF viewer. The CloudGate reference lives only in the central
  manifest.
- **Deletes are never applied** by write-back. A remote delete is logged to
  `conflicts` with resolution `logged: delete not auto-applied`; a human decides.
- Loop prevention: rows written in by a pull are recorded in a local shadow DB
  (`sync_shadow.db` in `staging_dir`) so the next push does not bounce them back
  up as that instance's own rows. (Verified by `test_sync.py`.)

Recommended rollout: run **push-only** (write-back off) first and use the import
bundle / a read-only aggregated view to see all three instances. Enable
write-back only if operators genuinely need every local app to display the other
offices' documents, and only after a dry run.

## Where to put central.db

`central.db` is a single SQLite file and must have exactly one authoritative
copy. Options, simplest first:

- **One instance hosts it locally**, the others reach it via a UNC path
  (`\\OFFICE-PC\arkeo-central\central.db`). Fine for three low-rate desktops on a
  LAN. SQLite over SMB is not ideal for heavy concurrency, but three machines
  polling every 10–15 s with short transactions stay well within that.
- **A tiny HTTP wrapper** on the host machine (one Flask/FastAPI endpoint that
  owns the local `central.db` and exposes push/pull) is the safer choice if the
  instances are remote or the share is flaky. The daemon is structured so this
  swap touches only the transport, not the sync logic.

Never place `central.db` *on* CloudGate or any multi-writer sync folder —
concurrent writers corrupt SQLite.

## Phase 5 — fallback / resilience

- **Central store unreachable:** a cycle that can't open `central.db` raises and
  is caught by the loop (logged to stderr); the next cycle retries. Nothing is
  lost — push re-derives changes from the live DB each time, and `--once` runs
  simply fail and are retried on the next scheduled tick.
- **App DB locked (app open):** push is read-only so it still works; write-back
  pull defers and retries later. The pull cursor only advances after a
  successful write pass, so a deferred cycle never skips data.
- **Interrupted mid-cycle:** writes to the central store are per-table
  transactions; a crash leaves the store consistent and the next cycle recomputes
  from the local DB and the stored cursors. Re-running is always safe
  (idempotent) — the acceptance test runs every cycle twice to prove it.
- **CloudGate upload fails / stub mode:** the file stays in staging and is listed
  in `pending_upload.tsv` and `doc_manifest.pending=1`; records sync regardless,
  and the upload is retried on a later cycle once a real transport is configured.
- **Losing a laptop:** everything it pushed is already in the central store; its
  documents survive in `central.db` and any import bundle.

## Testing

```powershell
python test_sync.py
```

Builds throwaway Arkeo DBs (faithful to the real schema at migration 7), runs
real sync cycles, and asserts: propagation, idempotency (every cycle run twice),
cross-instance dedup, conflict logging, write-back with user remapping, loop
prevention, soft delete, the content-addressed manifest, a loadable import
bundle, and auto-adjusting instance identity. Exit 0 means all checks passed
(currently **27/27**).
