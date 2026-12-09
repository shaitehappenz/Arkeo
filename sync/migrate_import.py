"""Migrate per-PC backup bundles into the central store (run on server-arrival day).

Each Arkeo machine exports a migration bundle from Settings -> Backup & migration:
a folder containing `arkeo.db`, `pdfs/`, and `manifest.json`. This tool ingests one
or many such bundles into the central `central.db` + blob store, de-duplicating
documents by PDF SHA-256 and linking cross-PC duplicates — exactly what the live
client/server sync then serves. Idempotent: re-running imports nothing new.

Usage:
  python migrate_import.py --central-db ./data/central.db --blob-dir ./data/blobs \
      --bundle "D:/usb/migration-PC1-..." --bundle "D:/usb/migration-PC2-..."
  # or point at a folder that holds all the bundle folders:
  python migrate_import.py --central-db ... --blob-dir ... --bundles-dir "D:/usb/bundles"

After importing, start server.py against the same central-db/blob-dir and point the
5 clients at it — they pull the migrated records and push anything new.
"""
from __future__ import annotations

import argparse
import glob
import os
import sqlite3
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib      # noqa: E402
import server       # noqa: E402
import client       # noqa: E402


def import_bundle(srv: "server.Server", bundle_dir: str) -> tuple[str, int]:
    manifest = {}
    mpath = os.path.join(bundle_dir, "manifest.json")
    if os.path.isfile(mpath):
        import json
        with open(mpath, "r", encoding="utf-8-sig") as fh:
            manifest = json.load(fh)
    instance = str(manifest.get("instance_id") or os.path.basename(bundle_dir.rstrip("/\\")))
    db = os.path.join(bundle_dir, "arkeo.db")
    pdfs = os.path.join(bundle_dir, "pdfs")
    if not os.path.isfile(db):
        raise SystemExit(f"no arkeo.db in bundle: {bundle_dir}")

    app = synclib.connect(db, readonly=True)
    total = 0
    try:
        user_names = {u["id"]: u["username"] for u in app.execute("SELECT id, username FROM users")}
        for table in client.PUSH_TABLES:
            try:
                local = list(app.execute(f"SELECT * FROM {table}"))
            except sqlite3.Error:
                continue  # table not present in this build/bundle
            rows, all_rowids = [], []
            for r in local:
                d = client.build_payload(table, r, user_names, instance)
                rowid = d["id"]
                all_rowids.append(rowid)
                logical, file_hash = client.logical_for(table, d, instance, pdfs)
                if table == "documents" and file_hash:
                    path = synclib.resolved_file_path(d, pdfs)
                    if path and os.path.isfile(path):
                        ext = os.path.splitext(path)[1].lower() or ".pdf"
                        with open(path, "rb") as fh:
                            srv.store_blob(file_hash, ext, fh.read())
                rows.append({"rowid": rowid, "logical_id": logical,
                             "file_hash": file_hash, "payload": d})
            total += srv.push(instance, table, rows, all_rowids).get("pushed", 0)
    finally:
        app.close()
    return instance, total


def main():
    ap = argparse.ArgumentParser(description="Import Arkeo backup bundles into the central store")
    ap.add_argument("--central-db", required=True)
    ap.add_argument("--blob-dir", required=True)
    ap.add_argument("--bundle", action="append", default=[], help="a bundle folder (repeatable)")
    ap.add_argument("--bundles-dir", help="a folder containing many bundle folders")
    args = ap.parse_args()

    bundles = list(args.bundle)
    if args.bundles_dir:
        for d in sorted(glob.glob(os.path.join(args.bundles_dir, "*"))):
            if os.path.isdir(d) and os.path.isfile(os.path.join(d, "arkeo.db")):
                bundles.append(d)
    if not bundles:
        raise SystemExit("No bundles given. Use --bundle or --bundles-dir.")

    srv = server.Server({"central_db_path": args.central_db, "blob_dir": args.blob_dir, "token": "import"})
    grand = 0
    for b in bundles:
        inst, n = import_bundle(srv, b)
        print(f"  imported {os.path.basename(b)}  (instance {inst}): {n} records")
        grand += n
    print(f"Done. {len(bundles)} bundle(s), {grand} records applied to {args.central_db}.")


if __name__ == "__main__":
    main()
