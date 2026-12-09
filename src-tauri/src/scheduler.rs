use crate::db::DbPool;
use crate::documents::status;
use crate::{mailer, settings};
use std::sync::Arc;
use std::time::Duration;

/// Spawn a background thread that periodically checks for overdue Pending
/// documents and sends overdue notifications (deduplicated via notifications_log).
///
/// Uses a dedicated OS thread with a simple sleep loop so it does not depend on
/// an ambient Tokio runtime (Tauri's setup hook is not inside one).
pub fn spawn(pool: DbPool) {
    let pool = Arc::new(pool);
    std::thread::Builder::new()
        .name("arkeo-overdue-scheduler".into())
        .spawn(move || {
            // Small initial delay so startup isn't blocked.
            std::thread::sleep(Duration::from_secs(20));
            // Back up on first pass, then once per day.
            let mut last_backup = std::time::Instant::now()
                .checked_sub(Duration::from_secs(24 * 3600))
                .unwrap_or_else(std::time::Instant::now);
            loop {
                if let Err(e) = tick(&pool) {
                    log::warn!("overdue scheduler tick failed: {e:?}");
                }
                if last_backup.elapsed() >= Duration::from_secs(24 * 3600) {
                    match crate::backup::export_backup(&pool, false) {
                        Ok(path) => log::info!("daily backup written to {path}"),
                        Err(e) => log::warn!("daily backup failed: {e:?}"),
                    }
                    last_backup = std::time::Instant::now();
                }
                std::thread::sleep(Duration::from_secs(300)); // every 5 minutes
            }
        })
        .expect("failed to spawn overdue scheduler thread");
}

/// One scheduler pass. Public for testing the dedup logic path.
pub fn tick(pool: &DbPool) -> crate::error::AppResult<()> {
    let cfg = settings::load(pool)?;
    // If email isn't configured, there's nothing to do.
    if cfg.smtp_sender.trim().is_empty() || cfg.recipients.is_empty() {
        return Ok(());
    }

    let overdue_docs = find_newly_overdue(pool, cfg.overdue_hours)?;
    for (id, doc_type, sender) in overdue_docs {
        let (subject, body) = mailer::templates::overdue(&doc_type, &sender, cfg.overdue_hours);
        // Ignore send errors here; mailer logs failures to notifications_log.
        let _ = mailer::send(pool, Some(id), "overdue", &subject, &body);
    }
    Ok(())
}

/// Find Pending documents that are overdue and have not yet had an overdue
/// notification logged (success or failure) — prevents duplicate spamming.
fn find_newly_overdue(
    pool: &DbPool,
    overdue_hours: i64,
) -> crate::error::AppResult<Vec<(i64, String, String)>> {
    let conn = crate::db::conn(pool)?;
    let mut stmt = conn.prepare(
        "SELECT d.id, d.document_type, d.sender, d.scanned_at, d.status
         FROM documents d
         WHERE d.status IN ('Received','Pending')
           AND NOT EXISTS (
               SELECT 1 FROM notifications_log n
               WHERE n.document_id = d.id AND n.type = 'overdue'
           )",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, dtype, sender, scanned_at, st) = row?;
        if status::is_overdue(&st, &scanned_at, overdue_hours) {
            out.push((id, dtype, sender));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use rusqlite::params;

    #[test]
    fn dedup_excludes_already_notified() {
        let conn = crate::db::in_memory().unwrap();
        let old = (chrono::Utc::now() - chrono::Duration::hours(48)).to_rfc3339();
        conn.execute(
            "INSERT INTO documents (file_path, document_type, sender, date_received, scanned_by, scanned_at, status, remarks, updated_at)
             VALUES ('a.pdf','Memo','X','2026-10-01', 1, ?1, 'Pending', NULL, ?1)",
            params![old],
        )
        .unwrap();
        let id = conn.last_insert_rowid();

        // Query mirrors find_newly_overdue with no notification yet → should match.
        let count_before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM documents d WHERE d.status='Pending'
                 AND NOT EXISTS (SELECT 1 FROM notifications_log n WHERE n.document_id=d.id AND n.type='overdue')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count_before, 1);

        // After logging an overdue notification, it should be excluded.
        conn.execute(
            "INSERT INTO notifications_log (document_id, type, recipient, status, sent_at, error)
             VALUES (?1, 'overdue', 'a@b.com', 'success', ?2, NULL)",
            params![id, crate::db::now_iso()],
        )
        .unwrap();
        let count_after: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM documents d WHERE d.status='Pending'
                 AND NOT EXISTS (SELECT 1 FROM notifications_log n WHERE n.document_id=d.id AND n.type='overdue')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count_after, 0);
    }
}
