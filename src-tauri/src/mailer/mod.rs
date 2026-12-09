pub mod templates;

use crate::db::{now_iso, DbPool};
use crate::error::{AppError, AppResult};
use crate::{secrets, settings};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};
use rusqlite::params;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationDto {
    pub id: i64,
    pub document_id: Option<i64>,
    #[serde(rename = "type")]
    pub kind: String,
    pub recipient: String,
    pub status: String,
    pub sent_at: String,
    pub error: Option<String>,
    /// Exact subject/body sent, stored so a resend reproduces the original.
    pub subject: Option<String>,
    pub body: Option<String>,
}

/// Build the SMTP transport for Gmail using the stored sender + App Password.
fn build_transport(sender: &str) -> AppResult<SmtpTransport> {
    let password = secrets::get_gmail_password()?
        .ok_or_else(|| AppError::ErrEmailFailed("Gmail App Password is not set.".into()))?;
    let creds = Credentials::new(sender.to_string(), password);
    let transport = SmtpTransport::starttls_relay("smtp.gmail.com")
        .map_err(|e| AppError::ErrEmailFailed(format!("SMTP setup: {e}")))?
        .port(587)
        .credentials(creds)
        .build();
    Ok(transport)
}

/// Send one email to all recipients and log each outcome (with the exact
/// subject/body for faithful resend). Returns Ok even if some sends fail
/// (failures are logged and surfaced in the UI), but Err if config is missing.
pub fn send(
    pool: &DbPool,
    document_id: Option<i64>,
    kind: &str,
    subject: &str,
    body: &str,
) -> AppResult<()> {
    let cfg = settings::load(pool)?;
    if cfg.smtp_sender.trim().is_empty() {
        return Err(AppError::ErrEmailFailed("Sender address is not set.".into()));
    }

    // Recipients = configured list plus the document's own owner email (if any),
    // so the owner is notified about their document.
    let mut recipients: Vec<String> = cfg.recipients.clone();
    if let Some(doc_id) = document_id {
        if let Ok(conn) = crate::db::conn(pool) {
            use rusqlite::OptionalExtension;
            let owner: Option<String> = conn
                .query_row(
                    "SELECT owner_email FROM documents WHERE id = ?1",
                    params![doc_id],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()
                .ok()
                .flatten()
                .flatten();
            if let Some(email) = owner {
                let email = email.trim().to_string();
                if !email.is_empty()
                    && !recipients.iter().any(|r| r.eq_ignore_ascii_case(&email))
                {
                    recipients.push(email);
                }
            }
        }
    }

    if recipients.is_empty() {
        return Err(AppError::ErrEmailFailed("No recipients configured.".into()));
    }
    let transport = build_transport(&cfg.smtp_sender)?;

    for to in &recipients {
        let result = (|| -> Result<(), String> {
            let email = Message::builder()
                .from(
                    cfg.smtp_sender
                        .parse()
                        .map_err(|e| format!("bad sender: {e}"))?,
                )
                .to(to.parse().map_err(|e| format!("bad recipient: {e}"))?)
                .subject(subject)
                .body(body.to_string())
                .map_err(|e| format!("build: {e}"))?;
            transport.send(&email).map_err(|e| format!("send: {e}"))?;
            Ok(())
        })();

        log_notification(pool, document_id, kind, to, subject, body, &result);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn log_notification(
    pool: &DbPool,
    document_id: Option<i64>,
    kind: &str,
    recipient: &str,
    subject: &str,
    body: &str,
    result: &Result<(), String>,
) {
    if let Ok(conn) = crate::db::conn(pool) {
        let (status, err) = match result {
            Ok(()) => ("success", None),
            Err(e) => ("failure", Some(e.as_str())),
        };
        let _ = conn.execute(
            "INSERT INTO notifications_log
                (document_id, type, recipient, status, sent_at, error, subject, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![document_id, kind, recipient, status, now_iso(), err, subject, body],
        );
    }
}

fn map_notification(r: &rusqlite::Row) -> rusqlite::Result<NotificationDto> {
    Ok(NotificationDto {
        id: r.get(0)?,
        document_id: r.get(1)?,
        kind: r.get(2)?,
        recipient: r.get(3)?,
        status: r.get(4)?,
        sent_at: r.get(5)?,
        error: r.get(6)?,
        subject: r.get(7)?,
        body: r.get(8)?,
    })
}

const NOTIF_COLUMNS: &str =
    "id, document_id, type, recipient, status, sent_at, error, subject, body";

/// List notifications tied to a single document (newest first).
pub fn list_for_document(pool: &DbPool, document_id: i64) -> AppResult<Vec<NotificationDto>> {
    let conn = crate::db::conn(pool)?;
    let sql = format!(
        "SELECT {NOTIF_COLUMNS} FROM notifications_log WHERE document_id = ?1 ORDER BY sent_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![document_id], map_notification)?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// List recent notification log entries.
pub fn list(pool: &DbPool) -> AppResult<Vec<NotificationDto>> {
    let conn = crate::db::conn(pool)?;
    let sql = format!(
        "SELECT {NOTIF_COLUMNS} FROM notifications_log ORDER BY sent_at DESC LIMIT 500"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], map_notification)?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// Counts for the notifications dashboard: (total, sent, failed, last 24h).
pub fn summary(pool: &DbPool) -> AppResult<(i64, i64, i64, i64)> {
    let conn = crate::db::conn(pool)?;
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM notifications_log", [], |r| r.get(0))?;
    let sent: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications_log WHERE status='success'", [], |r| r.get(0),
    )?;
    let failed: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications_log WHERE status!='success'", [], |r| r.get(0),
    )?;
    let cutoff = (chrono::Utc::now() - chrono::Duration::hours(24)).to_rfc3339();
    let last24h: i64 = conn.query_row(
        "SELECT COUNT(*) FROM notifications_log WHERE sent_at >= ?1", params![cutoff], |r| r.get(0),
    )?;
    Ok((total, sent, failed, last24h))
}

/// Fetch a single notification (for resend).
pub fn get(pool: &DbPool, id: i64) -> AppResult<NotificationDto> {
    let conn = crate::db::conn(pool)?;
    use rusqlite::OptionalExtension;
    let sql = format!("SELECT {NOTIF_COLUMNS} FROM notifications_log WHERE id = ?1");
    conn.query_row(&sql, params![id], map_notification)
        .optional()?
        .ok_or_else(|| AppError::ErrNotFound("notification".into()))
}
