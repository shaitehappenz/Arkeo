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
import shutil
import sqlite3
import sys
import tempfile
import zipfile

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


def _find_db_dir(root: str) -> str | None:
    """Return the folder containing arkeo.db within `root` (root or one level in)."""
    if os.path.isfile(os.path.join(root, "arkeo.db")):
        return root
    for name in sorted(os.listdir(root)):
        sub = os.path.join(root, name)
        if os.path.isdir(sub) and os.path.isfile(os.path.join(sub, "arkeo.db")):
            return sub
    return None


def collect_bundles(paths: list[str], bundles_dir: str | None) -> list[str]:
    """Gather bundle sources: explicit folders/zips plus everything in a directory.
    Accepts both bundle FOLDERS and .zip files (zips are expanded at import time)."""
    out: list[str] = list(paths)
    if bundles_dir:
        for p in sorted(glob.glob(os.path.join(bundles_dir, "*"))):
            if p.lower().endswith(".zip"):
                out.append(p)
            elif os.path.isdir(p) and _find_db_dir(p):
                out.append(p)
    return out


def import_all(srv: "server.Server", sources: list[str]) -> tuple[int, int]:
    """Import every bundle (folder or .zip). Returns (bundle_count, record_count)."""
    grand = 0
    done = 0
    for src in sources:
        tmp = None
        try:
            if src.lower().endswith(".zip"):
                tmp = tempfile.mkdtemp(prefix="arkeo_bundle_")
                with zipfile.ZipFile(src) as zf:
                    zf.extractall(tmp)
                bundle_dir = _find_db_dir(tmp)
                if not bundle_dir:
                    print(f"  SKIP {os.path.basename(src)}: no arkeo.db inside zip")
                    continue
            else:
                bundle_dir = _find_db_dir(src) or src
            inst, n = import_bundle(srv, bundle_dir)
            print(f"  imported {os.path.basename(src)}  (instance {inst}): {n} records")
            grand += n
            done += 1
        except Exception as e:
            print(f"  ERROR importing {os.path.basename(src)}: {e}")
        finally:
            if tmp:
                shutil.rmtree(tmp, ignore_errors=True)
    return done, grand


def main():
    ap = argparse.ArgumentParser(description="Import Arkeo backup bundles into the central store")
    ap.add_argument("--central-db", required=True)
    ap.add_argument("--blob-dir", required=True)
    ap.add_argument("--bundle", action="append", default=[], help="a bundle folder or .zip (repeatable)")
    ap.add_argument("--bundles-dir", help="a folder holding many bundle folders and/or .zip files")
    args = ap.parse_args()

    sources = collect_bundles(args.bundle, args.bundles_dir)
    if not sources:
        raise SystemExit("No bundles found. Use --bundle or --bundles-dir.")

    srv = server.Server({"central_db_path": args.central_db, "blob_dir": args.blob_dir, "token": "import"})
    count, grand = import_all(srv, sources)
    print(f"Done. {count} bundle(s), {grand} records applied to {args.central_db}.")


if __name__ == "__main__":
    main()
