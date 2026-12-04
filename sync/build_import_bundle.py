"""Phase 4 — Build a portable import bundle from the central store.

The bundle is a self-contained folder the eventual Arkeo server can ingest in one
pass. It is a SNAPSHOT: building it never mutates the central store or any app DB.

Bundle contents:
  central.db          copy of the central store (source of truth at snapshot time)
  documents.json      one record per live (non-deleted) logical document, deduped
                      across instances, with its CloudGate ref and provenance
  doc_manifest.json   content-addressed file manifest (hash -> cloudgate_path/size)
  id_map.json         logical_id -> every (instance, table, rowid) that produced it
  conflicts.json      unresolved conflicts, carried along for human review
  summary.json        counts + capacity at snapshot time
  README_import.md    how the server should consume the bundle

Usage:
  python build_import_bundle.py --config config.json --out ./import_bundle
"""
from __future__ import annotations

import argparse
import json
import os
import shutil

import synclib
import doc_uploader


def _dump(path: str, obj) -> None:
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(obj, fh, indent=2, sort_keys=True, default=str)


def build(cfg: dict, out_dir: str) -> dict:
    os.makedirs(out_dir, exist_ok=True)
    central = synclib.init_central(cfg["central_db_path"])
    try:
        # 1) Verbatim snapshot of the central store (atomic sqlite backup).
        dest_db = os.path.join(out_dir, "central.db")
        snap = __import__("sqlite3").connect(dest_db)
        try:
            central.backup(snap)
        finally:
            snap.close()

        # 2) Live, deduped documents keyed by logical_id. Last writer wins so the
        #    bundle agrees with what the daemon converged on.
        latest: dict[str, dict] = {}
        for r in central.execute(
            "SELECT * FROM sync_records WHERE source_table='documents' ORDER BY central_updated_at"
        ):
            latest[r["logical_id"]] = dict(r)

        documents = []
        for logical, rec in latest.items():
            if rec["deleted"]:
                continue
            payload = json.loads(rec["payload_json"])
            man = central.execute(
                "SELECT cloudgate_path, size, ext, pending FROM doc_manifest WHERE hash=?",
                (rec["doc_file_hash"],),
            ).fetchone() if rec["doc_file_hash"] else None
            sources = [
                {"instance": m["source_instance"], "table": m["source_table"], "rowid": m["source_rowid"]}
                for m in central.execute(
                    "SELECT source_instance, source_table, source_rowid FROM id_map WHERE logical_id=?",
                    (logical,),
                )
            ]
            documents.append({
                "logical_id": logical,
                "file_hash": rec["doc_file_hash"],
                "cloudgate_path": man["cloudgate_path"] if man else None,
                "file_pending_upload": bool(man["pending"]) if man else None,
                "fields": payload,
                "sources": sources,
                "central_updated_at": rec["central_updated_at"],
            })

        _dump(os.path.join(out_dir, "documents.json"), documents)

        # 3) Supporting manifests.
        _dump(os.path.join(out_dir, "doc_manifest.json"),
              [dict(r) for r in central.execute("SELECT * FROM doc_manifest")])
        id_map: dict[str, list] = {}
        for r in central.execute("SELECT * FROM id_map"):
            id_map.setdefault(r["logical_id"], []).append(
                {"instance": r["source_instance"], "table": r["source_table"], "rowid": r["source_rowid"]}
            )
        _dump(os.path.join(out_dir, "id_map.json"), id_map)
        _dump(os.path.join(out_dir, "conflicts.json"),
              [dict(r) for r in central.execute("SELECT * FROM conflicts WHERE resolution IS NULL")])

        cap = doc_uploader.capacity_report(central)
        offices = central.execute(
            "SELECT COUNT(*) FROM sync_records WHERE source_table='offices' AND deleted=0"
        ).fetchone()[0]
        open_conflicts = central.execute(
            "SELECT COUNT(*) FROM conflicts WHERE resolution IS NULL"
        ).fetchone()[0]
        summary = {
            "built_at": synclib.now_iso(),
            "live_documents": len(documents),
            "live_offices": offices,
            "open_conflicts": open_conflicts,
            "capacity": cap,
        }
        _dump(os.path.join(out_dir, "summary.json"), summary)

        with open(os.path.join(out_dir, "README_import.md"), "w", encoding="utf-8") as fh:
            fh.write(_IMPORT_README)

        central.commit()  # no-op; snapshot/backup take no write locks on source
        print(f"Bundle written to {out_dir}: {summary['live_documents']} documents, "
              f"{offices} offices, {open_conflicts} open conflicts, "
              f"{cap['total_gb']} GB of files ({cap['pending_uploads']} pending upload).")
        return summary
    finally:
        central.close()


_IMPORT_README = """# Arkeo import bundle

A snapshot of the central sync store, ready for one-pass ingestion by the Arkeo
server. Building it did not modify any live data.

## Files
- `central.db`        — full copy of the central store (authoritative snapshot).
- `documents.json`    — deduped live documents (one row per real-world document),
                        each with its field values, CloudGate file ref, and the
                        list of instances/rowids it came from.
- `doc_manifest.json` — content-addressed file manifest (SHA-256 -> path/size).
- `id_map.json`       — logical_id -> contributing (instance, table, rowid) list.
- `conflicts.json`    — unresolved field conflicts; resolve these BEFORE or during
                        import. They are never auto-decided.
- `summary.json`      — counts and storage usage at snapshot time.

## Suggested server import order
1. Load `doc_manifest.json`; confirm every `pending=0` file is reachable in
   CloudGate at `cloudgate_path`. Resolve any `pending=1` files first.
2. Review `conflicts.json`. For each row, a human picks the winning value; record
   the decision before importing the affected document.
3. Import `documents.json`. Use `logical_id` as the natural key so re-running the
   import is idempotent (match on `logical_id`/`file_hash`, insert-or-update).
   Do NOT trust the per-instance `rowid`s as primary keys — they collide across
   instances by design; let the server assign its own ids.
4. Map `fields._scanned_by_username` to a server user (create a placeholder if the
   user does not exist yet), rather than trusting the original numeric `scanned_by`.
5. `deleted` documents are already excluded from `documents.json`; the full history
   (including soft-deletes) remains in `central.db` if you need to audit it.

## Idempotency
Re-importing the same bundle must not create duplicates: match on `logical_id`
(equivalently the PDF `file_hash`). This mirrors how the daemon dedups across the
three instances.
"""


def main():
    ap = argparse.ArgumentParser(description="Build an Arkeo import bundle from the central store")
    ap.add_argument("--config", required=True)
    ap.add_argument("--out", default="./import_bundle")
    args = ap.parse_args()
    cfg = synclib.load_config(args.config)
    build(cfg, synclib.expand(args.out))


if __name__ == "__main__":
    main()
