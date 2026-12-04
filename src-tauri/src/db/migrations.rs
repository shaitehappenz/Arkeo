use crate::auth::password;
use crate::db::now_iso;
use crate::error::AppResult;
use rusqlite::Connection;

/// Default initial Super Admin credentials (must change on first login).
pub const DEFAULT_ADMIN_USERNAME: &str = "admin";
pub const DEFAULT_ADMIN_PASSWORD: &str = "ChangeMe!123";

type Migration = (i64, &'static str, fn(&Connection) -> AppResult<()>);

/// Ordered migrations. Add new ones with incrementing versions; never edit applied ones.
fn migrations() -> Vec<Migration> {
    vec![
        (1, "initial schema", m001_initial),
        (2, "seed roles and super admin", m002_seed),
        (3, "routing lifecycle, archived flag, offices, batch pages", m003_routing_and_offices),
        (4, "snapshot notification subject/body for faithful resend", m004_notification_snapshot),
        (5, "budget tracking", m005_budget),
        (6, "budget transaction report fields", m006_budget_tx_fields),
        (7, "document owner email", m007_owner_email),
        (8, "officer and receiving roles", m008_roles),
    ]
}

/// Apply all migrations not yet recorded in `schema_version`.
///
/// Foreign-key enforcement is turned OFF for the duration of migrations (and
/// restored afterward) so that migrations which rebuild a referenced table
/// (SQLite's drop-and-recreate pattern, e.g. changing a CHECK constraint on
/// `users`) don't trip FK constraint checks. This matches SQLite's documented
/// table-redefinition procedure. FK toggling must happen outside any transaction.
pub fn run(conn: &mut Connection) -> AppResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let result = run_migrations(conn);
    // Restore enforcement for normal app use on this (pooled) connection.
    let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
    result
}

fn run_migrations(conn: &mut Connection) -> AppResult<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version    INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        )",
        [],
    )?;

    let applied: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT version FROM schema_version")?;
        let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
        rows.collect::<Result<_, _>>()?
    };

    for (version, _name, func) in migrations() {
        if applied.contains(&version) {
            continue;
        }
        let tx = conn.transaction()?;
        func(&tx)?;
        tx.execute(
            "INSERT INTO schema_version (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![version, now_iso()],
        )?;
        tx.commit()?;
    }

    Ok(())
}

fn m001_initial(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE users (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            username        TEXT NOT NULL UNIQUE,
            password_hash   TEXT NOT NULL,
            role            TEXT NOT NULL CHECK(role IN ('SuperAdmin','Admin','Encoder')),
            is_active       INTEGER NOT NULL DEFAULT 1,
            force_pw_change INTEGER NOT NULL DEFAULT 0,
            created_at      TEXT NOT NULL
        );

        CREATE TABLE documents (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            file_path     TEXT NOT NULL,
            document_type TEXT NOT NULL,
            sender        TEXT NOT NULL,
            date_received TEXT NOT NULL,
            scanned_by    INTEGER NOT NULL REFERENCES users(id),
            scanned_at    TEXT NOT NULL,
            status        TEXT NOT NULL CHECK(status IN ('Pending','Processing','Archived','Returned')),
            remarks       TEXT,
            updated_at    TEXT NOT NULL
        );
        CREATE INDEX idx_documents_status ON documents(status);
        CREATE INDEX idx_documents_scanned_by ON documents(scanned_by);
        CREATE INDEX idx_documents_date_received ON documents(date_received);

        CREATE TABLE status_history (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            document_id INTEGER NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
            old_status  TEXT,
            new_status  TEXT NOT NULL,
            changed_by  INTEGER NOT NULL REFERENCES users(id),
            changed_at  TEXT NOT NULL
        );
        CREATE INDEX idx_status_history_doc ON status_history(document_id);

        CREATE TABLE audit_log (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id    INTEGER REFERENCES users(id),
            action     TEXT NOT NULL,
            target     TEXT,
            details    TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX idx_audit_created ON audit_log(created_at);

        CREATE TABLE settings (
            key   TEXT PRIMARY KEY,
            value TEXT
        );

        CREATE TABLE notifications_log (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            document_id INTEGER REFERENCES documents(id) ON DELETE SET NULL,
            type        TEXT NOT NULL,
            recipient   TEXT NOT NULL,
            status      TEXT NOT NULL,
            sent_at     TEXT NOT NULL,
            error       TEXT
        );
        CREATE INDEX idx_notifications_doc ON notifications_log(document_id);
        "#,
    )?;
    Ok(())
}

fn m002_seed(conn: &Connection) -> AppResult<()> {
    // Seed default settings.
    let defaults: &[(&str, &str)] = &[
        ("archive_folder", ""),
        (
            "scanner_path",
            r"C:\Program Files\NAPS2\NAPS2.Console.exe",
        ),
        ("scanner_profile", ""),
        ("scanner_driver", ""),
        ("scanner_device", ""),
        ("smtp_sender", ""),
        ("smtp_password_set", "0"),
        ("recipients", "[]"),
        ("notify_on_any_status", "0"),
        ("overdue_hours", "24"),
        ("idle_timeout_minutes", "10"),
        ("login_max_fails", "5"),
        ("login_cooldown_minutes", "15"),
    ];
    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![k, v],
        )?;
    }

    // Seed exactly one Super Admin with a forced password change.
    let hash = password::hash_password(DEFAULT_ADMIN_PASSWORD)?;
    conn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at)
         VALUES (?1, ?2, 'SuperAdmin', 1, 1, ?3)",
        rusqlite::params![DEFAULT_ADMIN_USERNAME, hash, now_iso()],
    )?;

    Ok(())
}

/// Migration 3:
/// - New routing-lifecycle status set: Received, Pending, For Approval, Released, Returned.
/// - `archived` is now a separate deliberate flag (not a status).
/// - Add `office` and `page_count` to documents.
/// - Add an `offices` reference table (managed by Super Admin).
/// Rebuilds the documents table because SQLite cannot alter CHECK constraints in place.
fn m003_routing_and_offices(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        -- Offices reference list (managed by Super Admin).
        CREATE TABLE IF NOT EXISTS offices (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            name       TEXT NOT NULL UNIQUE,
            is_active  INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL
        );

        -- Rebuild documents with the new schema.
        CREATE TABLE documents_new (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            file_path     TEXT NOT NULL,
            document_type TEXT NOT NULL,
            sender        TEXT NOT NULL,
            office        TEXT NOT NULL DEFAULT '',
            date_received TEXT NOT NULL,
            scanned_by    INTEGER NOT NULL REFERENCES users(id),
            scanned_at    TEXT NOT NULL,
            status        TEXT NOT NULL CHECK(status IN ('Received','Pending','For Approval','Released','Returned')),
            page_count    INTEGER NOT NULL DEFAULT 1,
            archived      INTEGER NOT NULL DEFAULT 0,
            archived_at   TEXT,
            remarks       TEXT,
            updated_at    TEXT NOT NULL
        );

        -- Migrate existing rows, mapping old statuses onto the new model.
        -- Old 'Archived' becomes Released + archived flag; 'Processing' -> For Approval.
        INSERT INTO documents_new
            (id, file_path, document_type, sender, office, date_received, scanned_by,
             scanned_at, status, page_count, archived, archived_at, remarks, updated_at)
        SELECT
            id, file_path, document_type, sender, sender, date_received, scanned_by, scanned_at,
            CASE status
                WHEN 'Pending' THEN 'Pending'
                WHEN 'Processing' THEN 'For Approval'
                WHEN 'Archived' THEN 'Released'
                WHEN 'Returned' THEN 'Returned'
                ELSE 'Received'
            END,
            1,
            CASE status WHEN 'Archived' THEN 1 ELSE 0 END,
            CASE status WHEN 'Archived' THEN updated_at ELSE NULL END,
            remarks, updated_at
        FROM documents;

        DROP TABLE documents;
        ALTER TABLE documents_new RENAME TO documents;

        CREATE INDEX idx_documents_status ON documents(status);
        CREATE INDEX idx_documents_scanned_by ON documents(scanned_by);
        CREATE INDEX idx_documents_date_received ON documents(date_received);
        CREATE INDEX idx_documents_office ON documents(office);
        CREATE INDEX idx_documents_archived ON documents(archived);
        "#,
    )?;

    // Seed a few starter offices so the picker/filters aren't empty on first use.
    for name in [
        "Office of the Provincial Administrator",
        "Office of the Governor",
        "Records Section",
        "Human Resource Management Office",
        "Provincial Accounting Office",
    ] {
        conn.execute(
            "INSERT OR IGNORE INTO offices (name, is_active, created_at) VALUES (?1, 1, ?2)",
            rusqlite::params![name, now_iso()],
        )?;
    }

    Ok(())
}

/// Migration 4: store the exact subject + body of each notification so that
/// resending reproduces the original wording (not a message rebuilt from the
/// document's current state).
fn m004_notification_snapshot(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        ALTER TABLE notifications_log ADD COLUMN subject TEXT;
        ALTER TABLE notifications_log ADD COLUMN body TEXT;
        "#,
    )?;
    Ok(())
}

/// Migration 5: office budget tracking.
/// - `budgets`: named allocations (centavos) created by a user.
/// - `budget_transactions`: SUPPLEMENT/DEDUCTION movements, cascade-deleted with their budget.
/// The balance is computed from `initial_amount` + transaction sums, not stored.
fn m005_budget(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE budgets (
            id             INTEGER PRIMARY KEY AUTOINCREMENT,
            title          TEXT NOT NULL,
            description    TEXT,
            initial_amount INTEGER NOT NULL DEFAULT 0,
            created_by     INTEGER NOT NULL REFERENCES users(id),
            created_at     TEXT NOT NULL,
            updated_at     TEXT NOT NULL
        );
        CREATE INDEX idx_budgets_created_at ON budgets(created_at);

        CREATE TABLE budget_transactions (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            budget_id   INTEGER NOT NULL REFERENCES budgets(id) ON DELETE CASCADE,
            kind        TEXT NOT NULL CHECK(kind IN ('SUPPLEMENT','DEDUCTION')),
            amount      INTEGER NOT NULL,
            particulars TEXT NOT NULL,
            reference   TEXT,
            created_by  INTEGER NOT NULL REFERENCES users(id),
            created_at  TEXT NOT NULL
        );
        CREATE INDEX idx_budget_tx_budget ON budget_transactions(budget_id);
        CREATE INDEX idx_budget_tx_created_at ON budget_transactions(created_at);
        "#,
    )?;
    Ok(())
}

/// Migration 6: extra reporting fields on each budget transaction.
/// - `txn_date`: the voucher/transaction date (YYYY-MM-DD), distinct from when it was entered.
/// - `payee`: the payee/recipient (deduction) or source (supplement).
/// - `category`: an optional expense/fund category for grouping in reports.
/// Existing rows get NULL and fall back to the entry date / em dash in the UI.
fn m006_budget_tx_fields(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        ALTER TABLE budget_transactions ADD COLUMN txn_date TEXT;
        ALTER TABLE budget_transactions ADD COLUMN payee TEXT;
        ALTER TABLE budget_transactions ADD COLUMN category TEXT;
        "#,
    )?;
    Ok(())
}

/// Migration 7: the email of the document owner, captured at scan time and used
/// as an additional notification recipient. Existing rows get NULL.
fn m007_owner_email(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("ALTER TABLE documents ADD COLUMN owner_email TEXT;")?;
    Ok(())
}

/// Migration 8: replace the single `Encoder` role with two task-specific roles:
/// - `Receiving` — scan only, sees only their own scans.
/// - `Officer`   — scan, see all records, process documents, use the budget monitor.
/// SQLite cannot alter a CHECK constraint in place, so rebuild `users`. Existing
/// `Encoder` accounts are migrated to `Officer` (the closest capability match).
/// FK enforcement is off for the whole migration run (see `run`), so dropping the
/// referenced `users` table is safe; row ids are preserved so every foreign key
/// (documents.scanned_by, budgets.created_by, etc.) stays valid.
fn m008_roles(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE users_new (
            id              INTEGER PRIMARY KEY AUTOINCREMENT,
            username        TEXT NOT NULL UNIQUE,
            password_hash   TEXT NOT NULL,
            role            TEXT NOT NULL CHECK(role IN ('SuperAdmin','Admin','Officer','Receiving')),
            is_active       INTEGER NOT NULL DEFAULT 1,
            force_pw_change INTEGER NOT NULL DEFAULT 0,
            created_at      TEXT NOT NULL
        );

        INSERT INTO users_new (id, username, password_hash, role, is_active, force_pw_change, created_at)
        SELECT id, username, password_hash,
               CASE role WHEN 'Encoder' THEN 'Officer' ELSE role END,
               is_active, force_pw_change, created_at
        FROM users;

        DROP TABLE users;
        ALTER TABLE users_new RENAME TO users;
        "#,
    )?;
    Ok(())
}
