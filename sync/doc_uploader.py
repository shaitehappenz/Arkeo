"""Phase 3 — Scanned-document storage with content-addressed dedup.

Pluggable uploader: the actual CloudGate mechanism is NOT assumed. `mode`:
  - "stub"   : copy the file into a local staging dir and record it as pending.
               (default, safe — nothing is lost; wire the real uploader later.)
  - "folder" : copy into a CloudGate desktop-sync folder (treated as uploaded).
  - "http"   : POST to a confirmed CloudGate REST endpoint.

Dedup is by SHA-256: a hash already in doc_manifest reuses its cloudgate_path and
is never re-uploaded. Capacity is tracked and warned at the configured threshold.
"""
from __future__ import annotations

import os
import shutil
import sqlite3

import synclib


def _cloudgate_path(instance: str, file_hash: str, ext: str) -> str:
    return f"/vault-docs/{instance}/{file_hash[:2]}/{file_hash}{ext}"


def _do_upload(cfg: dict, local_path: str, file_hash: str, ext: str) -> tuple[str | None, bool]:
    """Perform the actual transfer per the configured mode.

    Returns (cloudgate_path, confirmed_uploaded). confirmed_uploaded is False for
    the stub so the manifest row stays pending=1 until a real upload is wired in.
    """
    cg = cfg.get("cloudgate", {}) or {}
    mode = cg.get("mode", "stub")
    instance = cfg["instance_id"]
    target = _cloudgate_path(instance, file_hash, ext)

    if mode == "folder":
        sync_folder = synclib.expand(cg.get("sync_folder", ""))
        if not sync_folder:
            raise ValueError("cloudgate.sync_folder is required for mode 'folder'")
        dest = os.path.join(sync_folder, target.lstrip("/").replace("/", os.sep))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        if not os.path.exists(dest):
            shutil.copy2(local_path, dest)
        return target, True

    if mode == "http":
        import requests  # imported lazily; only needed for http mode
        endpoint = cg.get("http_endpoint", "")
        if not endpoint:
            raise ValueError("cloudgate.http_endpoint is required for mode 'http'")
        headers = {}
        if cg.get("http_token"):
            headers["Authorization"] = f"Bearer {cg['http_token']}"
        with open(local_path, "rb") as fh:
            resp = requests.put(
                endpoint.rstrip("/") + target,
                data=fh,
                headers=headers,
                timeout=120,
            )
        resp.raise_for_status()
        return target, True

    # mode == "stub": stage locally, record pending, do not claim upload.
    staging = cfg.get("staging_dir") or os.path.join(os.getcwd(), "sync-staging")
    dest = os.path.join(staging, file_hash[:2], f"{file_hash}{ext}")
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    if not os.path.exists(dest):
        shutil.copy2(local_path, dest)
    _append_pending(staging, file_hash, ext, target, local_path)
    return target, False


def _append_pending(staging: str, file_hash: str, ext: str, target: str, src: str) -> None:
    os.makedirs(staging, exist_ok=True)
    line = f"{file_hash}\t{ext}\t{target}\t{src}\n"
    path = os.path.join(staging, "pending_upload.tsv")
    existing = ""
    if os.path.exists(path):
        with open(path, "r", encoding="utf-8") as fh:
            existing = fh.read()
    if file_hash not in existing:
        with open(path, "a", encoding="utf-8") as fh:
            fh.write(line)


def upload_to_cloudgate(central: sqlite3.Connection, cfg: dict, local_path: str,
                        source_rowid: int) -> str | None:
    """Hash, dedup, upload (per mode), update doc_manifest + capacity.

    Returns the cloudgate_path (may be a planned path for the stub), or None if
    the file could not be read.
    """
    file_hash = synclib.sha256_file(local_path)
    if not file_hash:
        return None
    ext = os.path.splitext(local_path)[1].lower() or ".pdf"

    row = central.execute(
        "SELECT cloudgate_path, pending FROM doc_manifest WHERE hash = ?", (file_hash,)
    ).fetchone()
    if row is not None:
        # Already known. If it was still pending and we can now confirm, retry.
        if row["pending"] and cfg.get("cloudgate", {}).get("mode", "stub") != "stub":
            cg_path, confirmed = _do_upload(cfg, local_path, file_hash, ext)
            central.execute(
                "UPDATE doc_manifest SET cloudgate_path=?, pending=?, uploaded_at=? WHERE hash=?",
                (cg_path, 0 if confirmed else 1,
                 synclib.now_iso() if confirmed else None, file_hash),
            )
            central.commit()
            return cg_path
        return row["cloudgate_path"]

    size = os.path.getsize(local_path)
    cg_path, confirmed = _do_upload(cfg, local_path, file_hash, ext)
    central.execute(
        """INSERT INTO doc_manifest (hash, cloudgate_path, size, ext, uploaded_at,
                                     source_instance, source_rowid, pending)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)""",
        (file_hash, cg_path, size, ext,
         synclib.now_iso() if confirmed else None,
         cfg["instance_id"], source_rowid, 0 if confirmed else 1),
    )
    _bump_capacity(central, cfg, size)
    central.commit()
    return cg_path


def _bump_capacity(central: sqlite3.Connection, cfg: dict, size: int) -> None:
    central.execute(
        "UPDATE storage_usage SET total_bytes = total_bytes + ?, updated_at = ? WHERE id = 1",
        (size, synclib.now_iso()),
    )
    total = central.execute("SELECT total_bytes FROM storage_usage WHERE id=1").fetchone()[0]
    warn = int(cfg.get("capacity_warn_gb", 80)) * 1024 ** 3
    cap = int(cfg.get("capacity_gb", 100)) * 1024 ** 3
    if total >= cap:
        print(f"[CAPACITY] CRITICAL: {total/1024**3:.1f} GB used — at/over the "
              f"{cfg.get('capacity_gb',100)} GB tier. Uploads should stop.")
    elif total >= warn:
        print(f"[CAPACITY] WARNING: {total/1024**3:.1f} GB used — past the "
              f"{cfg.get('capacity_warn_gb',80)} GB warning threshold.")


def capacity_report(central: sqlite3.Connection) -> dict:
    total = central.execute("SELECT total_bytes FROM storage_usage WHERE id=1").fetchone()[0]
    files = central.execute("SELECT COUNT(*) FROM doc_manifest").fetchone()[0]
    pending = central.execute("SELECT COUNT(*) FROM doc_manifest WHERE pending=1").fetchone()[0]
    return {"total_bytes": total, "total_gb": round(total / 1024 ** 3, 3),
            "files": files, "pending_uploads": pending}
