"""Phase 2 — Arkeo central sync server (internet-reachable).

A small, dependency-free HTTP service that owns the authoritative central store
(`central.db`) and a content-addressed blob store for scanned PDFs. The 5 Arkeo
machines reach it over the internet (behind HTTPS — see SERVER.md) and sync
through it; they never touch each other directly and never need a LAN.

Endpoints (all require `Authorization: Bearer <token>` except /health):
  GET  /health                       -> {"ok": true, ...}
  HEAD /blob/<sha256>                -> 200 if the PDF is already stored, else 404
  PUT  /blob/<sha256>?ext=.pdf       -> store raw bytes (content-addressed, deduped)
  GET  /blob/<sha256>               -> download the PDF bytes
  POST /push    {instance_id, table, rows[], all_rowids[]}
                                     -> upsert rows into central, flag conflicts,
                                        soft-delete rows the instance dropped
  GET  /pull?instance=&table=&since= -> changes from OTHER instances since `since`

Run:
  python server.py --config server.config.json
"""
from __future__ import annotations

import argparse
import json
import os
import ssl
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

import synclib

# Fields compared across instances to raise a human-review conflict. Must never
# be auto-resolved silently — last-writer-wins converges the data, the conflict
# row preserves the losing value.
CONFLICT_FIELDS = {
    "documents": ["status", "owner_email", "remarks", "document_type", "office", "archived"],
    "offices": ["is_active"],
    "users": ["role", "is_active"],
    "budgets": ["title", "initial_amount", "description"],
    "budget_transactions": [],  # mirrored only; no cross-instance conflict fields
}

# Tables accepted by /push and /pull.
ALLOWED_TABLES = set(CONFLICT_FIELDS.keys())

_LOCK = threading.Lock()  # serialize writes to the single central.db


class Server:
    def __init__(self, cfg: dict):
        self.cfg = cfg
        self.central_db = synclib.expand(cfg["central_db_path"])
        self.blob_dir = synclib.expand(cfg["blob_dir"])
        self.token = cfg["token"]
        os.makedirs(self.blob_dir, exist_ok=True)
        # Create the schema once up front.
        synclib.init_central(self.central_db).close()

    def conn(self):
        return synclib.connect(self.central_db)

    # --- blobs ---------------------------------------------------------
    def blob_path(self, h: str, ext: str = ".pdf") -> str:
        return os.path.join(self.blob_dir, h[:2], f"{h}{ext}")

    def find_blob(self, h: str) -> str | None:
        folder = os.path.join(self.blob_dir, h[:2])
        if os.path.isdir(folder):
            for name in os.listdir(folder):
                if name.startswith(h):
                    return os.path.join(folder, name)
        return None

    def store_blob(self, h: str, ext: str, data: bytes) -> None:
        dest = self.blob_path(h, ext)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        if not os.path.exists(dest):
            with open(dest, "wb") as fh:
                fh.write(data)
        c = self.conn()
        try:
            exists = c.execute("SELECT 1 FROM doc_manifest WHERE hash=?", (h,)).fetchone()
            if not exists:
                c.execute(
                    "INSERT INTO doc_manifest (hash, cloudgate_path, size, ext, uploaded_at, pending) "
                    "VALUES (?,?,?,?,?,0)",
                    (h, f"/blob/{h}", len(data), ext, synclib.now_iso()),
                )
                c.execute(
                    "UPDATE storage_usage SET total_bytes = total_bytes + ?, updated_at = ? WHERE id = 1",
                    (len(data), synclib.now_iso()),
                )
                c.commit()
        finally:
            c.close()

    # --- push ----------------------------------------------------------
    def push(self, instance: str, table: str, rows: list, all_rowids: list) -> dict:
        if table not in ALLOWED_TABLES:
            raise ValueError(f"table not allowed: {table}")
        c = self.conn()
        pushed = 0
        try:
            for r in rows:
                rowid = r["rowid"]
                logical = r["logical_id"]
                file_hash = r.get("file_hash")
                payload = json.dumps(r["payload"], sort_keys=True, default=str)
                existing = c.execute(
                    "SELECT payload_json, deleted FROM sync_records "
                    "WHERE source_instance=? AND source_table=? AND source_rowid=?",
                    (instance, table, rowid),
                ).fetchone()
                if existing is None:
                    c.execute(
                        "INSERT INTO sync_records (source_instance, source_table, source_rowid, "
                        "logical_id, payload_json, doc_file_hash, central_updated_at, deleted, sync_batch_id) "
                        "VALUES (?,?,?,?,?,?,?,0,?)",
                        (instance, table, rowid, logical, payload, file_hash, synclib.now_iso(), "http"),
                    )
                    c.execute(
                        "INSERT OR REPLACE INTO id_map (logical_id, source_instance, source_table, source_rowid) "
                        "VALUES (?,?,?,?)", (logical, instance, table, rowid),
                    )
                    pushed += 1
                    self._detect_conflict(c, table, logical, r["payload"], instance)
                elif existing["payload_json"] != payload or existing["deleted"] == 1:
                    c.execute(
                        "UPDATE sync_records SET payload_json=?, logical_id=?, doc_file_hash=?, "
                        "central_updated_at=?, deleted=0 "
                        "WHERE source_instance=? AND source_table=? AND source_rowid=?",
                        (payload, logical, file_hash, synclib.now_iso(), instance, table, rowid),
                    )
                    pushed += 1
                    self._detect_conflict(c, table, logical, r["payload"], instance)
            # Soft-delete: rows this instance previously pushed that are gone now.
            present = set(all_rowids)
            for row in c.execute(
                "SELECT source_rowid FROM sync_records WHERE source_instance=? AND source_table=? AND deleted=0",
                (instance, table),
            ).fetchall():
                if row["source_rowid"] not in present:
                    c.execute(
                        "UPDATE sync_records SET deleted=1, central_updated_at=? "
                        "WHERE source_instance=? AND source_table=? AND source_rowid=?",
                        (synclib.now_iso(), instance, table, row["source_rowid"]),
                    )
                    pushed += 1
            c.commit()
        finally:
            c.close()
        return {"pushed": pushed}

    def _detect_conflict(self, c, table, logical, payload, me):
        for o in c.execute(
            "SELECT source_instance, payload_json FROM sync_records "
            "WHERE logical_id=? AND source_instance!=? AND source_table=? AND deleted=0",
            (logical, me, table),
        ).fetchall():
            op = json.loads(o["payload_json"])
            for f in CONFLICT_FIELDS.get(table, []):
                a, b = str(payload.get(f, "")), str(op.get(f, ""))
                if a != b:
                    dup = c.execute(
                        "SELECT 1 FROM conflicts WHERE logical_id=? AND field_name=? AND resolution IS NULL",
                        (logical, f),
                    ).fetchone()
                    if not dup:
                        c.execute(
                            "INSERT INTO conflicts (logical_id, field_name, value_a, value_b, "
                            "source_a, source_b, flagged_at, resolution) VALUES (?,?,?,?,?,?,?,NULL)",
                            (logical, f, a, b, me, o["source_instance"], synclib.now_iso()),
                        )

    # --- pull ----------------------------------------------------------
    def pull(self, instance: str, table: str, since: str) -> dict:
        if table not in ALLOWED_TABLES:
            raise ValueError(f"table not allowed: {table}")
        c = self.conn()
        try:
            rows = c.execute(
                "SELECT * FROM sync_records WHERE source_table=? AND source_instance!=? "
                "AND central_updated_at>? ORDER BY central_updated_at",
                (table, instance, since),
            ).fetchall()
            latest = {}
            newest = since
            for r in rows:
                latest[r["logical_id"]] = r
                if r["central_updated_at"] > newest:
                    newest = r["central_updated_at"]
            out = []
            for logical, r in latest.items():
                man = None
                if r["doc_file_hash"]:
                    man = c.execute(
                        "SELECT cloudgate_path, ext FROM doc_manifest WHERE hash=?",
                        (r["doc_file_hash"],),
                    ).fetchone()
                out.append({
                    "logical_id": logical,
                    "payload": json.loads(r["payload_json"]),
                    "deleted": r["deleted"],
                    "file_hash": r["doc_file_hash"],
                    "ext": man["ext"] if man else None,
                    "central_updated_at": r["central_updated_at"],
                })
            return {"rows": out, "cursor": newest}
        finally:
            c.close()


def make_handler(srv: Server):
    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *a):  # quiet by default
            pass

        def _authed(self) -> bool:
            auth = self.headers.get("Authorization", "")
            return auth == f"Bearer {srv.token}"

        def _send(self, code: int, obj=None, raw: bytes | None = None, ctype="application/json"):
            body = raw if raw is not None else json.dumps(obj or {}).encode()
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(body)

        def _body(self) -> bytes:
            n = int(self.headers.get("Content-Length", 0))
            return self.rfile.read(n) if n else b""

        def do_GET(self):
            u = urlparse(self.path)
            if u.path == "/health":
                return self._send(200, {"ok": True, "service": "arkeo-sync"})
            if not self._authed():
                return self._send(401, {"error": "unauthorized"})
            if u.path.startswith("/blob/"):
                h = u.path.split("/blob/", 1)[1]
                p = srv.find_blob(h)
                if not p:
                    return self._send(404, {"error": "not found"})
                with open(p, "rb") as fh:
                    return self._send(200, raw=fh.read(), ctype="application/pdf")
            if u.path == "/pull":
                q = parse_qs(u.query)
                try:
                    res = srv.pull(q["instance"][0], q["table"][0], q.get("since", ["1970-01-01T00:00:00Z"])[0])
                except Exception as e:
                    return self._send(400, {"error": str(e)})
                with _LOCK:
                    return self._send(200, res)
            return self._send(404, {"error": "no route"})

        def do_HEAD(self):
            u = urlparse(self.path)
            if u.path.startswith("/blob/"):
                if not self._authed():
                    return self._send(401)
                h = u.path.split("/blob/", 1)[1]
                return self._send(200 if srv.find_blob(h) else 404)
            return self._send(404)

        def do_PUT(self):
            u = urlparse(self.path)
            if not self._authed():
                return self._send(401, {"error": "unauthorized"})
            if u.path.startswith("/blob/"):
                h = u.path.split("/blob/", 1)[1]
                ext = parse_qs(u.query).get("ext", [".pdf"])[0]
                data = self._body()
                with _LOCK:
                    srv.store_blob(h, ext, data)
                return self._send(200, {"stored": True, "size": len(data)})
            return self._send(404, {"error": "no route"})

        def do_POST(self):
            u = urlparse(self.path)
            if not self._authed():
                return self._send(401, {"error": "unauthorized"})
            if u.path == "/push":
                try:
                    data = json.loads(self._body() or b"{}")
                    with _LOCK:
                        res = srv.push(data["instance_id"], data["table"],
                                       data.get("rows", []), data.get("all_rowids", []))
                    return self._send(200, res)
                except Exception as e:
                    return self._send(400, {"error": str(e)})
            return self._send(404, {"error": "no route"})

    return Handler


def serve(cfg: dict):
    srv = Server(cfg)
    host = cfg.get("host", "0.0.0.0")
    port = int(cfg.get("port", 8787))
    httpd = ThreadingHTTPServer((host, port), make_handler(srv))
    cert = synclib.expand(cfg.get("tls_cert", "") or "")
    key = synclib.expand(cfg.get("tls_key", "") or "")
    scheme = "http"
    if cert and key:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, key)
        httpd.socket = ctx.wrap_socket(httpd.socket, server_side=True)
        scheme = "https"
    print(f"Arkeo sync server on {scheme}://{host}:{port}  (central: {srv.central_db})")
    httpd.serve_forever()


def build_config(config_path: str | None) -> dict:
    """Config precedence: environment variables override the JSON file, which
    overrides built-in defaults. Env is how hosted deploys (Fly.io, Docker)
    supply the secret token without committing it to the repo."""
    cfg: dict = {
        "central_db_path": "/data/central.db",
        "blob_dir": "/data/blobs",
        "host": "0.0.0.0",
        "port": 8787,
        "token": "",
    }
    if config_path and os.path.isfile(config_path):
        with open(config_path, "r", encoding="utf-8-sig") as fh:
            cfg.update(json.load(fh))
    env = os.environ
    if env.get("ARKEO_SYNC_TOKEN"):
        cfg["token"] = env["ARKEO_SYNC_TOKEN"]
    if env.get("ARKEO_CENTRAL_DB_PATH"):
        cfg["central_db_path"] = env["ARKEO_CENTRAL_DB_PATH"]
    if env.get("ARKEO_BLOB_DIR"):
        cfg["blob_dir"] = env["ARKEO_BLOB_DIR"]
    if env.get("ARKEO_HOST"):
        cfg["host"] = env["ARKEO_HOST"]
    if env.get("PORT") or env.get("ARKEO_PORT"):
        cfg["port"] = int(env.get("PORT") or env.get("ARKEO_PORT"))
    return cfg


def main():
    ap = argparse.ArgumentParser(description="Arkeo central sync server")
    ap.add_argument("--config", default=None, help="optional JSON config; env vars override it")
    args = ap.parse_args()
    cfg = build_config(args.config)
    if not str(cfg.get("token", "")).strip():
        raise SystemExit("No token set. Provide ARKEO_SYNC_TOKEN env var or a 'token' in --config.")
    serve(cfg)


if __name__ == "__main__":
    main()
