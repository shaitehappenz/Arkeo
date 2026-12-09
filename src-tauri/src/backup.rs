//! Portable backups + migration bundles.
//!
//! Each PC can back itself up with zero infrastructure: a consistent snapshot of
//! the local database, optionally with the scanned PDFs and a manifest, written
//! to `%APPDATA%\Arkeo\Backups`. When the dedicated server arrives, the
//! "migration bundle" (DB + PDFs + manifest) from each machine is imported into
//! the central store in one pass (see sync/migrate_import.py), with no data loss.
//!
//! Two kinds:
//!   - `backup-<instance>-<ts>`     : DB snapshot + manifest (small; made daily).
//!   - `migration-<instance>-<ts>`  : DB + all PDFs + manifest (carry to server).

use crate::db::{now_iso, DbPool};
use crate::error::{AppError, AppResult};
use crate::settings;
use rusqlite::params;
use serde::Serialize;
use std::path::{Path, PathBuf};

const KEEP_DAILY: usize = 14;

/// Bundle format version. Bump when the on-disk layout changes so future
/// importers (and the eventual central server) can detect and adapt.
pub const FORMAT_VERSION: i64 = 1;

fn backups_root() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Arkeo")
        .join("Backups")
}

/// A stable id for THIS machine, generated once and persisted in `settings`.
/// Labels backups so bundles from different PCs stay distinct at migration time.
pub fn machine_instance_id(pool: &DbPool) -> AppResult<String> {
    let conn = crate::db::conn(pool)?;
    let existing: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key='instance_id'", [], |r| r.get(0))
        .ok()
        .filter(|v: &String| !v.trim().is_empty());
    if let Some(v) = existing {
        return Ok(v);
    }
    let host = hostname_safe();
    let id = format!("{host}-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('instance_id', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![id],
    )?;
    Ok(id)
}

fn hostname_safe() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "arkeo".into());
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() { "arkeo".into() } else { cleaned }
}

/// Create a backup. `full` additionally copies the scanned PDFs so the folder is
/// a self-contained migration bundle. Returns the backup folder path.
pub fn export_backup(pool: &DbPool, full: bool) -> AppResult<String> {
    let root = backups_root();
    std::fs::create_dir_all(&root)
        .map_err(|e| AppError::internal(format!("create backups dir: {e}")))?;

    let instance = machine_instance_id(pool)?;
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let prefix = if full { "migration" } else { "backup" };
    let dir = root.join(format!("{prefix}-{instance}-{ts}"));
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::internal(format!("create backup folder: {e}")))?;

    // 1) Consistent DB snapshot via VACUUM INTO (a standalone, defragmented copy).
    let db_dest = dir.join("arkeo.db");
    {
        let conn = crate::db::conn(pool)?;
        let target = db_dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{target}'"))?;
    }

    // 2) Counts + metadata for the manifest.
    let (docs, users, offices, budgets, schema_version, archive) = {
        let conn = crate::db::conn(pool)?;
        let c = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        (
            c("SELECT COUNT(*) FROM documents"),
            c("SELECT COUNT(*) FROM users"),
            c("SELECT COUNT(*) FROM offices"),
            c("SELECT COUNT(*) FROM budgets"),
            c("SELECT COALESCE(MAX(version),0) FROM schema_version"),
            settings::resolved_archive_folder(pool),
        )
    };

    // 3) PDFs (migration bundle only).
    let mut copied = 0i64;
    if full {
        let pdfs = dir.join("pdfs");
        std::fs::create_dir_all(&pdfs).ok();
        let conn = crate::db::conn(pool)?;
        let mut stmt = conn.prepare("SELECT file_path FROM documents")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for fp in rows.flatten() {
            let src = resolve_in_archive(&fp, &archive);
            if src.is_file() {
                let name = src.file_name().map(|n| n.to_os_string());
                if let Some(name) = name {
                    if std::fs::copy(&src, pdfs.join(&name)).is_ok() {
                        copied += 1;
                    }
                }
            }
        }
    }

    // 4) Manifest.
    let manifest = serde_json::json!({
        "arkeo_backup": true,
        "format_version": FORMAT_VERSION,
        "instance_id": instance,
        "app_version": env!("CARGO_PKG_VERSION"),
        "schema_version": schema_version,
        "created_at": now_iso(),
        "full": full,
        "counts": {"documents": docs, "users": users, "offices": offices, "budgets": budgets},
        "pdfs_copied": copied,
        "archive_folder": archive,
    });
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap())
        .map_err(|e| AppError::internal(format!("write manifest: {e}")))?;

    // 5) Keep only the most recent daily backups (migration bundles are kept).
    if !full {
        prune_daily(&root);
    }

    Ok(dir.to_string_lossy().to_string())
}

fn resolve_in_archive(file_path: &str, archive: &str) -> PathBuf {
    let p = Path::new(file_path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(archive).join(file_path)
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub name: String,
    pub path: String,
    pub created_at: String,
    pub full: bool,
    pub documents: i64,
    pub instance_id: String,
}

/// List available backups (newest first) by reading each folder's manifest.
pub fn list_backups() -> Vec<BackupInfo> {
    let root = backups_root();
    let mut out: Vec<BackupInfo> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join("arkeo.db").is_file())
        .map(|p| {
            let m = std::fs::read_to_string(p.join("manifest.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .unwrap_or_else(|| serde_json::json!({}));
            BackupInfo {
                name: p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(),
                path: p.to_string_lossy().to_string(),
                created_at: m.get("created_at").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                full: m.get("full").and_then(|v| v.as_bool()).unwrap_or(false),
                documents: m.get("counts").and_then(|c| c.get("documents")).and_then(|v| v.as_i64()).unwrap_or(0),
                instance_id: m.get("instance_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            }
        })
        .collect();
    out.sort_by(|a, b| b.name.cmp(&a.name)); // timestamp-suffixed names sort chronologically
    out
}

fn restore_marker_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Arkeo")
        .join("restore_pending.json")
}

/// Queue a restore from `source_dir` (a backup folder). The actual swap happens
/// at next startup, before the database is opened, so there's no file-lock
/// conflict with the running app. The caller should relaunch after this returns.
pub fn request_restore(source_dir: &str) -> AppResult<()> {
    let src = Path::new(source_dir);
    if !src.join("arkeo.db").is_file() {
        return Err(AppError::ErrValidation(
            "That folder is not a valid backup (no arkeo.db).".into(),
        ));
    }
    let marker = restore_marker_path();
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let body = serde_json::json!({ "source_dir": source_dir, "requested_at": now_iso() });
    std::fs::write(&marker, serde_json::to_vec_pretty(&body).unwrap())
        .map_err(|e| AppError::internal(format!("write restore marker: {e}")))?;
    Ok(())
}

/// Apply a queued restore, if any. Called ONCE at startup BEFORE the DB pool is
/// opened. Safely backs up the current DB first, then swaps in the backup's DB
/// and PDFs. Best-effort and self-healing: any failure clears the marker so the
/// app still starts.
pub fn apply_pending_restore(db_path: &Path) {
    apply_restore_inner(db_path, &restore_marker_path(), &backups_root());
}

/// Inner form with explicit marker/backups paths so it can be unit-tested
/// without touching real APPDATA.
fn apply_restore_inner(db_path: &Path, marker: &Path, backups_root_dir: &Path) {
    if !marker.is_file() {
        return;
    }
    let result = (|| -> std::io::Result<()> {
        let text = std::fs::read_to_string(marker)?;
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let source_dir = v.get("source_dir").and_then(|s| s.as_str()).unwrap_or("");
        let src_db = Path::new(source_dir).join("arkeo.db");
        if source_dir.is_empty() || !src_db.is_file() {
            return Ok(()); // nothing valid to restore
        }

        // Safety: copy the current DB aside before overwriting it.
        if db_path.is_file() {
            let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
            let safe = backups_root_dir.join(format!("pre-restore-{ts}"));
            std::fs::create_dir_all(&safe)?;
            let _ = std::fs::copy(db_path, safe.join("arkeo.db"));
        }

        // Swap in the backup DB and clear any stale WAL/shm sidecars.
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&src_db, db_path)?;
        for ext in ["-wal", "-shm"] {
            let side = PathBuf::from(format!("{}{}", db_path.to_string_lossy(), ext));
            let _ = std::fs::remove_file(side);
        }

        // Restore PDFs into the archive folder recorded in the restored DB.
        let pdfs = Path::new(source_dir).join("pdfs");
        if pdfs.is_dir() {
            if let Some(archive) = archive_folder_from_db(db_path) {
                let _ = std::fs::create_dir_all(&archive);
                if let Ok(entries) = std::fs::read_dir(&pdfs) {
                    for e in entries.flatten() {
                        if let Some(name) = e.file_name().to_str() {
                            let _ = std::fs::copy(e.path(), Path::new(&archive).join(name));
                        }
                    }
                }
            }
        }
        log::info!("restore applied from {source_dir}");
        Ok(())
    })();
    if let Err(e) = result {
        log::warn!("restore failed (starting normally): {e}");
    }
    // Always clear the marker so a bad restore can't loop.
    let _ = std::fs::remove_file(marker);
}

/// Read the archive_folder setting directly from a DB file (used at startup,
/// before the pool exists). Falls back to the default archive location.
fn archive_folder_from_db(db_path: &Path) -> Option<String> {
    let conn = rusqlite::Connection::open(db_path).ok()?;
    let configured: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key='archive_folder'", [], |r| r.get(0))
        .ok()
        .filter(|v: &String| !v.trim().is_empty());
    Some(configured.unwrap_or_else(settings::default_archive_folder))
}

fn prune_daily(root: &Path) {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("backup-"))
                    .unwrap_or(false)
        })
        .collect();
    dirs.sort(); // names are timestamp-suffixed, so lexical == chronological
    if dirs.len() > KEEP_DAILY {
        for old in &dirs[..dirs.len() - KEEP_DAILY] {
            let _ = std::fs::remove_dir_all(old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_swaps_db_and_clears_marker() {
        let base = std::env::temp_dir().join(format!("arkeo_rst_{}", uuid::Uuid::new_v4().simple()));
        let backups = base.join("Backups");
        std::fs::create_dir_all(&backups).unwrap();

        // Current (old) live DB.
        let live = base.join("arkeo.db");
        std::fs::write(&live, b"OLD-DB").unwrap();
        // A backup folder with the new DB.
        let src = base.join("backup-src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("arkeo.db"), b"NEW-DB").unwrap();
        // Marker pointing at the backup.
        let marker = base.join("restore_pending.json");
        std::fs::write(
            &marker,
            serde_json::to_vec(&serde_json::json!({"source_dir": src.to_string_lossy()})).unwrap(),
        )
        .unwrap();

        apply_restore_inner(&live, &marker, &backups);

        assert_eq!(std::fs::read(&live).unwrap(), b"NEW-DB", "live DB swapped to backup");
        assert!(!marker.is_file(), "marker cleared after restore");
        // The old DB was preserved under a pre-restore folder.
        let preserved = std::fs::read_dir(&backups)
            .unwrap()
            .flatten()
            .any(|e| e.path().join("arkeo.db").is_file());
        assert!(preserved, "previous DB backed up before overwrite");

        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn no_marker_is_a_noop() {
        let base = std::env::temp_dir().join(format!("arkeo_rst2_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&base).unwrap();
        let live = base.join("arkeo.db");
        std::fs::write(&live, b"KEEP").unwrap();
        apply_restore_inner(&live, &base.join("restore_pending.json"), &base.join("Backups"));
        assert_eq!(std::fs::read(&live).unwrap(), b"KEEP");
        std::fs::remove_dir_all(&base).ok();
    }
}
