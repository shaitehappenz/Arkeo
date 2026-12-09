# Arkeo centralized sync — deployment guide (Phase 2)

This is the **internet** sync: 5 Arkeo machines, no LAN, each with its own
connection, all syncing through **one small central server** you host. It is
offline-tolerant — a machine keeps working with no internet and catches up when
it reconnects — and it needs **no changes to the Arkeo app**: a separate client
reads/writes Arkeo's SQLite from the outside.

```
 PC1 ─┐
 PC2 ─┤   client.py (per machine)         server.py (one host)
 PC3 ─┼──  push/pull over HTTPS  ───────▶  central.db  +  blob store (PDFs)
 PC4 ─┤        (offline-tolerant)
 PC5 ─┘
```

Files: `server.py` (the host), `client.py` (each machine), `synclib.py`,
`schema.sql`, `*.config.example.json`, `test_e2e.py`. The older `sync_daemon.py`
is the LAN/shared-folder variant — ignore it for this internet setup.

## What syncs
- **documents** — push + write-back (every machine shows all machines' documents; the PDF is downloaded locally so the in-app viewer works).
- **users + roles** — push + write-back (an account/role created on one machine works on all, even offline, because the hash is replicated).
- **offices** — push + write-back (reference data).
- **budgets** — pushed up to the central store (centralized + backed up). Writing budgets back into each app is the next increment; for now view centralized budgets on the server.

Identity across machines is the **SHA-256 of each PDF** (local row ids differ per machine). Conflicts (same document edited two places) converge last-writer-wins and the losing value is kept in a **conflicts** table for a human. Deletes are **soft** centrally and never hard-applied to another machine.

## Fastest hosting paths (ready-made files in `deploy/`)

Pick one — all give you HTTPS:

- **Docker + Caddy (any VPS):** edit `deploy/Caddyfile` (your domain) and
  `server.config.json` (host `0.0.0.0`, port `8787`, data under `/data`), then
  `docker compose -f deploy/docker-compose.yml up -d`. Caddy auto-issues a free
  Let's Encrypt cert.
- **Fly.io (HTTPS built in):** from the `sync/` folder — `fly apps create <name>`,
  `fly volumes create arkeo_data --size 3 --region sin`, `fly secrets set
  ARKEO_SYNC_TOKEN=<token>`, then `fly deploy`. (`fly.toml` lives in `sync/`.)
- **Bare Linux VPS (no Docker):** copy `deploy/arkeo-sync.service` to systemd and
  put Caddy in front (`deploy/Caddyfile`, standalone variant).

On each of the 5 Windows PCs, register the client timer in one line:
`powershell deploy/install-client-task.ps1` (after creating `client.config.json`).

Arkeo shows a **"Synced … ago"** indicator in its sidebar, fed by the status file
the client writes each cycle — so staff can see at a glance that syncing is healthy.

## 1. Host the server

You need **one always-on, internet-reachable machine**. Cheapest options:
- A small VPS (~$4–6/mo: Hetzner, DigitalOcean, Vultr, Linode).
- A free small instance (Fly.io / Render) — fine for this low volume.
- An office PC with a stable public hostname (only if it's reliably on).

The scanned PDFs live on this host, so prefer one your office controls.

### Install & configure
```bash
# on the host (Python 3.9+ installed)
git clone https://github.com/shaitehappenz/Arkeo.git && cd Arkeo/sync
cp server.config.example.json server.config.json
# edit server.config.json: set a long random "token", and data paths
python server.py --config server.config.json
```
Generate the token with: `python -c "import secrets;print(secrets.token_urlsafe(32))"`

### HTTPS is mandatory (two easy ways)
The token and documents must not travel in clear text.
- **Reverse proxy (recommended):** run the server on `127.0.0.1:8787` and put **Caddy** in front — Caddy gets a free Let's Encrypt certificate automatically:
  ```
  sync.yourdomain.gov.ph {
      reverse_proxy 127.0.0.1:8787
  }
  ```
- **Direct TLS:** put a cert + key path in `tls_cert` / `tls_key` and the server speaks HTTPS itself.

### Keep it running (don't rely on a terminal)
- Linux: a tiny **systemd** service running `python server.py --config .../server.config.json`.
- Windows host: run it as a service with **NSSM**.

## 2. Set up each of the 5 machines
```powershell
# in the Arkeo\sync folder on each PC
Copy-Item client.config.example.json client.config.json
# edit: central_url = https://<your server>, auth_token = the server token
python client.py --config client.config.json --once
```
You should see `pushed=… pulled=…`. Leave `instance_id: "auto"` — each machine
self-assigns a stable id.

### Run it on a schedule (Windows Task Scheduler)
- Program: `python`
- Arguments: `C:\path\to\sync\client.py --config C:\path\to\sync\client.config.json --once`
- Trigger: repeat every 1–2 minutes, indefinitely.

Running single `--once` runs on a timer is more robust than a long-lived loop
(survives reboots, can't wedge). Short poll = closer to live; idle cycles are cheap.

### First run safety
Set `writeback_dry_run: true` the first time and check the client log to see what
*would* be written into the live Arkeo DB. When it looks right, set it to `false`.
Write-back only runs while Arkeo is **closed** on that machine; if the app is open
the pull defers and retries.

## Security notes
- The **token** is the only credential — keep it secret; rotate by changing it on the server and all clients.
- **HTTPS everywhere** (above). Without it, the token and documents are exposed.
- User **password hashes replicate** (argon2 — safe to store; this is what enables offline login on every machine). Secrets like the Gmail app password stay in each machine's OS keychain and are **never** synced.
- Scanned PDFs are stored on the host — host it on infrastructure your office controls.

## Consolidating several PCs into ONE de-duplicated database (no server)

If you just want to combine multiple PCs' records into a single clean database
now — keeping only unique records — use the **merge** tool (distinct from the
server import below):

```bash
python merge_bundles.py --out ./merged --bundles-dir /path/to/collected/bundles
# one-click: drag the folder of bundles onto deploy/merge-bundles.bat
```

It de-duplicates documents by **PDF content hash**, users by **username**,
offices by **name**, and budgets/transactions by a natural key, remaps foreign
keys, copies only the unique PDFs, and prints a report of what was kept vs
skipped. The output (`merged/arkeo.db` + `pdfs/` + `manifest.json`) is a normal
bundle: restore a PC from it (Settings → Backup & migration), or import it into
the server later. Running it again is safe.

## Migrating from per-PC backups (server-arrival day)

Until the dedicated server exists, each PC backs itself up automatically (daily)
and can export a **migration bundle** from Arkeo → Settings → *Backup & migration*
(DB + all scanned PDFs + manifest, under `%APPDATA%\Arkeo\Backups`). When the
server arrives, collect each PC's bundle (USB/shared drive) and import them all at
once into the central store:

```bash
python migrate_import.py --central-db ./data/central.db --blob-dir ./data/blobs \
    --bundles-dir /path/to/collected/bundles
```

This de-duplicates documents by PDF hash, links cross-PC duplicates, and loads
users/offices/documents/budgets. Then start `server.py` against the same
`central-db`/`blob-dir` and point the 5 clients at it — they pull the migrated
records and push anything new. Re-running the import changes nothing (idempotent).

## Known limits (v1)
- **Budgets** are centralized (pushed) but not yet mirrored into each app's screen.
- Write-back does not de-duplicate a document that two machines scanned as byte-identical natively; it's content-addressed centrally (one blob) but a machine that pulls it while also owning an identical native copy could show two rows. Rare for distinct scans.
- Full sync each cycle sends current rows; fine at office volume, can be made incremental later.

## Verify
```
python test_e2e.py
```
Starts the real server in-process with 4 instances and checks offline→online
convergence, write-back view-all, user/role propagation, offices, budgets,
blob dedup, conflict logging, soft-delete, idempotency, and offline handling
(currently **22/22**).
