use crate::audit::{self, AuditDto};
use crate::commands::auth_cmd::require_session;
use crate::documents;
use crate::error::{AppError, AppResult};
use crate::mailer::{self, NotificationDto};
use crate::rbac::{self, Role};
use crate::secrets;
use crate::settings;
use crate::state::AppState;
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailOverview {
    pub sender: String,
    pub password_set: bool,
    pub recipients: Vec<String>,
    pub notify_on_any_status: bool,
    pub total: i64,
    pub sent: i64,
    pub failed: i64,
    pub last24h: i64,
}

/// Email configuration + delivery counts for the Notifications page header.
#[tauri::command]
pub fn email_overview(state: State<'_, AppState>, token: String) -> AppResult<EmailOverview> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;
    let cfg = settings::load(&state.pool)?;
    let (total, sent, failed, last24h) = mailer::summary(&state.pool)?;
    Ok(EmailOverview {
        sender: cfg.smtp_sender,
        password_set: secrets::has_gmail_password(),
        recipients: cfg.recipients,
        notify_on_any_status: cfg.notify_on_any_status,
        total,
        sent,
        failed,
        last24h,
    })
}

#[tauri::command]
pub fn list_audit(
    state: State<'_, AppState>,
    token: String,
    search: Option<String>,
) -> AppResult<Vec<AuditDto>> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    audit::list(&state.pool, search.as_deref())
}

#[tauri::command]
pub fn list_notifications(
    state: State<'_, AppState>,
    token: String,
) -> AppResult<Vec<NotificationDto>> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;
    mailer::list(&state.pool)
}

/// Notifications for one document. Receiving staff may only see their own docs;
/// Officer/Admin/Super Admin may see any.
#[tauri::command]
pub fn list_document_notifications(
    state: State<'_, AppState>,
    token: String,
    document_id: i64,
) -> AppResult<Vec<NotificationDto>> {
    let session = require_session(&state, &token)?;
    if session.role == Role::Receiving {
        let conn = crate::db::conn(&state.pool)?;
        let (owner, _) = documents::owner_and_status(&conn, document_id)?;
        if owner != session.user_id {
            return Err(AppError::ErrForbidden);
        }
    }
    mailer::list_for_document(&state.pool, document_id)
}

#[tauri::command]
pub fn resend_notification(
    state: State<'_, AppState>,
    token: String,
    notification_id: i64,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let note = mailer::get(&state.pool, notification_id)?;

    // Resend the exact original message that was recorded. Fall back to
    // rebuilding from the document only for old rows saved before snapshots
    // existed (subject/body are NULL there).
    let (subject, body) = match (note.subject.clone(), note.body.clone()) {
        (Some(s), Some(b)) if !s.is_empty() && !b.is_empty() => (s, b),
        _ => {
            let cfg = settings::load(&state.pool)?;
            if let Some(doc_id) = note.document_id {
                let doc = documents::get(&state.pool, doc_id, cfg.overdue_hours)?;
                match note.kind.as_str() {
                    "archived" => mailer::templates::archived(&doc.document_type, &doc.sender),
                    "overdue" => {
                        mailer::templates::overdue(&doc.document_type, &doc.sender, cfg.overdue_hours)
                    }
                    _ => mailer::templates::status_change(
                        &doc.document_type,
                        &doc.sender,
                        &doc.status,
                    ),
                }
            } else if note.kind == "test" {
                mailer::templates::test()
            } else {
                return Err(AppError::ErrValidation(
                    "Cannot resend this notification; its original content and document are gone."
                        .into(),
                ));
            }
        }
    };

    mailer::send(&state.pool, note.document_id, &note.kind, &subject, &body)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "notification_resent",
        Some(&notification_id.to_string()),
        None,
    );
    Ok(())
}
