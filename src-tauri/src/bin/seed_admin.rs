// Maintenance helper: reset (or create) the Super Admin `admin` account to a
// known password with the forced-change flag cleared, so you can log in directly.
//
// Usage: cargo run --bin seed_admin -- [password]
// Default password if none given: Arkeo!2026
//
// Operates on the same database the app uses: %APPDATA%\Arkeo\arkeo.db

use arkeo_lib::auth::password;
use arkeo_lib::db;
use std::path::PathBuf;

fn db_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Arkeo").join("arkeo.db")
}

fn main() {
    let new_password = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Arkeo!2026".to_string());

    let path = db_path();
    println!("Using database: {}", path.display());

    let pool = db::init_pool(&path).expect("failed to open/init database");
    let conn = pool.get().expect("failed to get connection");

    let hash = password::hash_password(&new_password).expect("hash failed");
    let now = db::now_iso();

    // Update if `admin` exists, otherwise insert a fresh Super Admin.
    let updated = conn
        .execute(
            "UPDATE users
             SET password_hash = ?1, role = 'SuperAdmin', is_active = 1, force_pw_change = 0
             WHERE username = 'admin'",
            rusqlite::params![hash],
        )
        .expect("update failed");

    if updated == 0 {
        conn.execute(
            "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at)
             VALUES ('admin', ?1, 'SuperAdmin', 1, 0, ?2)",
            rusqlite::params![hash, now],
        )
        .expect("insert failed");
        println!("Created Super Admin 'admin'.");
    } else {
        println!("Reset Super Admin 'admin'.");
    }

    println!("Username: admin");
    println!("Password: {new_password}");
    println!("Forced password change: OFF (you can log in directly).");
}
