use crate::auth::{SessionStore, ThrottleStore};
use crate::db::DbPool;
use std::time::Duration;

/// Shared application state injected into every Tauri command.
pub struct AppState {
    pub pool: DbPool,
    pub sessions: SessionStore,
    pub throttle: ThrottleStore,
}

impl AppState {
    pub fn new(pool: DbPool) -> Self {
        // Load security settings to seed session/throttle config.
        let idle_minutes = read_i64(&pool, "idle_timeout_minutes", 10);
        let max_fails = read_i64(&pool, "login_max_fails", 5) as u32;
        let cooldown_minutes = read_i64(&pool, "login_cooldown_minutes", 15);

        AppState {
            sessions: SessionStore::new(Duration::from_secs((idle_minutes * 60) as u64)),
            throttle: ThrottleStore::new(
                max_fails,
                Duration::from_secs((cooldown_minutes * 60) as u64),
            ),
            pool,
        }
    }

    /// Re-read security settings and apply to the live session/throttle stores.
    pub fn refresh_security_config(&self) {
        let idle_minutes = read_i64(&self.pool, "idle_timeout_minutes", 10);
        let max_fails = read_i64(&self.pool, "login_max_fails", 5) as u32;
        let cooldown_minutes = read_i64(&self.pool, "login_cooldown_minutes", 15);
        self.sessions
            .set_idle_timeout(Duration::from_secs((idle_minutes * 60) as u64));
        self.throttle.configure(
            max_fails,
            Duration::from_secs((cooldown_minutes * 60) as u64),
        );
    }
}

fn read_i64(pool: &DbPool, key: &str, default: i64) -> i64 {
    if let Ok(conn) = crate::db::conn(pool) {
        use rusqlite::OptionalExtension;
        if let Ok(Some(v)) = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                rusqlite::params![key],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .map(|o| o.flatten())
        {
            if let Ok(n) = v.parse::<i64>() {
                return n;
            }
        }
    }
    default
}
