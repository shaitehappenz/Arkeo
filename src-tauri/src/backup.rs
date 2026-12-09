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
use std::path::{Path, PathBuf};

const KEEP_DAILY: usize = 14;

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
