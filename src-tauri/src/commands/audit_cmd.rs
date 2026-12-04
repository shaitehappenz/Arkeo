use crate::audit::{self, AuditDto};
use crate::commands::auth_cmd::require_session;
use crate::documents;
use crate::error::{AppError, AppResult};
use crate::mailer::{self, NotificationDto};
use crate::rbac::{self, Role};
use crate::settings;
use crate::state::AppState;
use tauri::State;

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
