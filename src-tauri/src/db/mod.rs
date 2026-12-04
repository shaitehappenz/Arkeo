use crate::error::{AppError, AppResult};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
#[cfg(test)]
use rusqlite::Connection;
use std::path::Path;

pub mod migrations;

pub type DbPool = Pool<SqliteConnectionManager>;
pub type PooledConn = r2d2::PooledConnection<SqliteConnectionManager>;

/// Open (or create) the SQLite database at `path`, apply pragmas, and run migrations.
pub fn init_pool(path: &Path) -> AppResult<DbPool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("create db dir: {e}")))?;
    }

    let manager = SqliteConnectionManager::file(path).with_init(|c| {
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
    });

    let pool = Pool::builder()
        .max_size(8)
        .build(manager)
        .map_err(|e| AppError::internal(format!("build pool: {e}")))?;

    {
        let mut conn = pool.get()?;
        migrations::run(&mut conn)?;
    }

    Ok(pool)
}

/// Current UTC timestamp as ISO-8601 text (stored in all time columns).
pub fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Helper to get a pooled connection mapped to AppError.
pub fn conn(pool: &DbPool) -> AppResult<PooledConn> {
    pool.get().map_err(Into::into)
}

/// An in-memory database with migrations applied, used in unit tests.
#[cfg(test)]
pub fn in_memory() -> AppResult<Connection> {
    let mut c = Connection::open_in_memory()?;
    c.execute_batch("PRAGMA foreign_keys = ON;")?;
    migrations::run(&mut c)?;
    Ok(c)
}
