"""Merge several PCs' backup bundles into ONE de-duplicated Arkeo database.

Unlike migrate_import.py (which loads the sync *server* store), this produces a
single, directly-usable Arkeo database with duplicates removed — the thing you
want when consolidating 3 standalone PCs into one clean set before (or without)
a server.

De-duplication keys:
  documents           -> SHA-256 of the scanned PDF  (same scan on 2 PCs = 1 copy)
  users               -> username
  offices             -> name
  budgets             -> (title, initial_amount, created_at)
  budget_transactions -> (budget, kind, amount, particulars, created_at)

Foreign keys (scanned_by, created_by, budget_id) are remapped as rows are merged.
Operational per-PC data (status_history, audit_log, notifications, settings) is
taken from the first bundle only.

Output folder (same layout as a backup bundle, so it can be restored into a PC
or imported into the server later):
  <out>/arkeo.db      the merged, de-duplicated database
  <out>/pdfs/         the unique scanned PDFs
  <out>/manifest.json counts + a per-bundle duplicate report

Usage:
  python merge_bundles.py --out ./merged --bundle PC1 --bundle PC2 --bundle PC3
  python merge_bundles.py --out ./merged --bundles-dir ./collected
"""
from __future__ import annotations

import argparse
import glob
import hashlib
import json
import os
import shutil
import sqlite3
import sys
import tempfile
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synclib  # noqa: E402

MERGE_TABLES = ("users", "offices", "budgets", "budget_transactions", "documents")


def _find_db_dir(root: str) -> str | None:
    if os.path.isfile(os.path.join(root, "arkeo.db")):
        return root
    for name in sorted(os.listdir(root)):
        sub = os.path.join(root, name)
        if os.path.isdir(sub) and os.path.isfile(os.path.join(sub, "arkeo.db")):
            return sub
    return None


def collect_sources(paths, bundles_dir):
    out = list(paths)
    if bundles_dir:
        for p in sorted(glob.glob(os.path.join(bundles_dir, "*"))):
            if p.lower().endswith(".zip") or (os.path.isdir(p) and _find_db_dir(p)):
                out.append(p)
    return out


def _doc_key(row: dict, pdfs_dir: str):
    """Return (key, pdf_path_or_None). Content hash when the PDF is present,
    else a deterministic natural-key hash."""
    fp = row.get("file_path") or ""
    path = fp if os.path.isabs(fp) else os.path.join(pdfs_dir, os.path.basename(fp))
    h = synclib.sha256_file(path) if path and os.path.isfile(path) else None
    if h:
        return h, path
    nat = "|".join(str(row.get(k, "")) for k in ("scanned_at", "document_type", "owner_email", "date_received"))
    return "nat:" + hashlib.sha256(nat.encode()).hexdigest(), None


def _cols(conn, table):
    return {c[1] for c in conn.execute(f"PRAGMA table_info({table})").fetchall()}


def _insert(conn, table, data: dict) -> int:
    data = {k: v for k, v in data.items() if k != "id"}
    cols = ",".join(data)
    ph = ",".join("?" for _ in data)
    return conn.execute(f"INSERT INTO {table} ({cols}) VALUES ({ph})", list(data.values())).lastrowid


def merge(sources: list[str], out_dir: str) -> dict:
    if not sources:
        raise SystemExit("No bundles to merge.")
    os.makedirs(out_dir, exist_ok=True)
    out_pdfs = os.path.join(out_dir, "pdfs")
    os.makedirs(out_pdfs, exist_ok=True)
    out_db = os.path.join(out_dir, "arkeo.db")

    tmps: list[str] = []
    try:
        dirs = [_resolve(src, tmps) for src in sources]
        dirs = [d for d in dirs if d]
        if not dirs:
            raise SystemExit("No valid bundles (none contained arkeo.db).")

        # Base = first bundle: gives us the real Arkeo schema + its records.
        base = dirs[0]
        shutil.copy2(os.path.join(base, "arkeo.db"), out_db)
        _copy_pdfs(os.path.join(base, "pdfs"), out_pdfs)

        con = sqlite3.connect(out_db)
        con.row_factory = sqlite3.Row
        con.execute("PRAGMA foreign_keys = OFF")
        # Make the merged DB portable: use the default archive folder on use.
        try:
            con.execute("UPDATE settings SET value='' WHERE key='archive_folder'")
        except sqlite3.Error:
            pass

        # Seed de-dup sets from the base bundle.
        seen_docs = set()
        for r in con.execute("SELECT * FROM documents"):
            key, _ = _doc_key(dict(r), out_pdfs)
            seen_docs.add(key)
        seen_users = {u["username"]: u["id"] for u in con.execute("SELECT id, username FROM users")}
        seen_offices = {o["name"] for o in con.execute("SELECT name FROM offices")}
        seen_budgets, seen_tx = {}, set()
        if _has_table(con, "budgets"):
            for b in con.execute("SELECT * FROM budgets"):
                seen_budgets[(b["title"], b["initial_amount"], b["created_at"])] = b["id"]
        if _has_table(con, "budget_transactions"):
            for t in con.execute("SELECT * FROM budget_transactions"):
                seen_tx.add((t["budget_id"], t["kind"], t["amount"], t["particulars"], t["created_at"]))

        report = {"bundles": [], "merged_counts": {}}
        report["bundles"].append({"name": os.path.basename(base.rstrip("/\\")), "role": "base",
                                   "documents": len(seen_docs)})

        for bd in dirs[1:]:
            report["bundles"].append(
                _merge_one(con, bd, out_pdfs, seen_docs, seen_users, seen_offices, seen_budgets, seen_tx)
            )

        con.commit()
        # Final counts.
        for t in MERGE_TABLES:
            report["merged_counts"][t] = con.execute(f"SELECT COUNT(*) FROM {t}").fetchone()[0] if _has_table(con, t) else 0
        con.close()

        manifest = {
            "arkeo_backup": True, "format_version": 1, "merged": True,
            "created_at": synclib.now_iso(), "full": True,
            "bundles_merged": len(dirs), "report": report,
        }
        with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as fh:
            json.dump(manifest, fh, indent=2)
        return report
    finally:
        for t in tmps:
            shutil.rmtree(t, ignore_errors=True)


def _resolve(src: str, tmps: list[str]) -> str | None:
    if src.lower().endswith(".zip"):
        tmp = tempfile.mkdtemp(prefix="arkeo_merge_")
        tmps.append(tmp)
        with zipfile.ZipFile(src) as zf:
            zf.extractall(tmp)
        return _find_db_dir(tmp)
    return _find_db_dir(src) or (src if os.path.isfile(os.path.join(src, "arkeo.db")) else None)


def _copy_pdfs(src_pdfs: str, out_pdfs: str):
    if os.path.isdir(src_pdfs):
        for f in os.listdir(src_pdfs):
            s = os.path.join(src_pdfs, f)
            if os.path.isfile(s):
                shutil.copy2(s, os.path.join(out_pdfs, f))


def _has_table(con, name) -> bool:
    return con.execute(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?", (name,)
    ).fetchone() is not None


def _merge_one(con, bundle_dir, out_pdfs, seen_docs, seen_users, seen_offices, seen_budgets, seen_tx):
    name = os.path.basename(bundle_dir.rstrip("/\\"))
    src = synclib.connect(os.path.join(bundle_dir, "arkeo.db"), readonly=True)
    bpdfs = os.path.join(bundle_dir, "pdfs")
    stats = {"name": name, "documents_imported": 0, "documents_duplicate": 0,
             "users_added": 0, "offices_added": 0, "budgets_added": 0, "transactions_added": 0}
    try:
        # --- users (map every bundle user id -> consolidated id) ---
        umap = {}
        ucols = _cols(con, "users")
        for u in src.execute("SELECT * FROM users"):
            d = {k: v for k, v in dict(u).items() if k in ucols}
            uname = d.get("username")
            if uname in seen_users:
                umap[u["id"]] = seen_users[uname]
            else:
                nid = _insert(con, "users", d)
                seen_users[uname] = nid
                umap[u["id"]] = nid
                stats["users_added"] += 1

        # --- offices ---
        if _has_table(src, "offices"):
            ocols = _cols(con, "offices")
            for o in src.execute("SELECT * FROM offices"):
                if o["name"] in seen_offices:
                    continue
                _insert(con, "offices", {k: v for k, v in dict(o).items() if k in ocols})
                seen_offices.add(o["name"])
                stats["offices_added"] += 1

        # --- budgets (map bundle budget id -> consolidated id) ---
        bmap = {}
        if _has_table(src, "budgets") and _has_table(con, "budgets"):
            bcols = _cols(con, "budgets")
            for b in src.execute("SELECT * FROM budgets"):
                key = (b["title"], b["initial_amount"], b["created_at"])
                if key in seen_budgets:
                    bmap[b["id"]] = seen_budgets[key]
                    continue
                d = {k: v for k, v in dict(b).items() if k in bcols}
                d["created_by"] = umap.get(b["created_by"], b["created_by"])
                nid = _insert(con, "budgets", d)
                seen_budgets[key] = nid
                bmap[b["id"]] = nid
                stats["budgets_added"] += 1

        # --- budget_transactions ---
        if _has_table(src, "budget_transactions") and _has_table(con, "budget_transactions"):
            tcols = _cols(con, "budget_transactions")
            for t in src.execute("SELECT * FROM budget_transactions"):
                nb = bmap.get(t["budget_id"])
                if nb is None:
                    continue
                key = (nb, t["kind"], t["amount"], t["particulars"], t["created_at"])
                if key in seen_tx:
                    continue
                d = {k: v for k, v in dict(t).items() if k in tcols}
                d["budget_id"] = nb
                d["created_by"] = umap.get(t["created_by"], t["created_by"])
                _insert(con, "budget_transactions", d)
                seen_tx.add(key)
                stats["transactions_added"] += 1

        # --- documents (dedup by PDF content hash) ---
        dcols = _cols(con, "documents")
        for doc in src.execute("SELECT * FROM documents"):
            row = dict(doc)
            key, pdf_path = _doc_key(row, bpdfs)
            if key in seen_docs:
                stats["documents_duplicate"] += 1
                continue
            d = {k: v for k, v in row.items() if k in dcols}
            d["scanned_by"] = umap.get(doc["scanned_by"], doc["scanned_by"])
            if pdf_path and os.path.isfile(pdf_path):
                base = os.path.basename(pdf_path)
                shutil.copy2(pdf_path, os.path.join(out_pdfs, base))
                d["file_path"] = base
            _insert(con, "documents", d)
            seen_docs.add(key)
            stats["documents_imported"] += 1
    finally:
        src.close()
    return stats


def main():
    ap = argparse.ArgumentParser(description="Merge PC backup bundles into one de-duplicated Arkeo DB")
    ap.add_argument("--out", required=True, help="output folder for the merged bundle")
    ap.add_argument("--bundle", action="append", default=[], help="a bundle folder or .zip (repeatable)")
    ap.add_argument("--bundles-dir", help="a folder holding many bundle folders and/or .zip files")
    args = ap.parse_args()

    sources = collect_sources(args.bundle, args.bundles_dir)
    if not sources:
        raise SystemExit("No bundles found. Use --bundle or --bundles-dir.")

    report = merge(sources, args.out)
    print(f"Merged {report and len(report['bundles'])} bundle(s) into {args.out}\n")
    for b in report["bundles"]:
        if b.get("role") == "base":
            print(f"  {b['name']}: base ({b['documents']} documents)")
        else:
            print(f"  {b['name']}: +{b['documents_imported']} documents, "
                  f"{b['documents_duplicate']} duplicates skipped, "
                  f"+{b['users_added']} users, +{b['offices_added']} offices, "
                  f"+{b['budgets_added']} budgets")
    mc = report["merged_counts"]
    print(f"\nMerged totals: {mc.get('documents',0)} documents, {mc.get('users',0)} users, "
          f"{mc.get('offices',0)} offices, {mc.get('budgets',0)} budgets.")
    print(f"Output bundle: {args.out}  (arkeo.db + pdfs/ + manifest.json)")


if __name__ == "__main__":
    main()
