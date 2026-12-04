use crate::commands::auth_cmd::require_session;
use crate::documents::status::DocStatus;
use crate::documents::{self, DocFilter, DocumentDto, ScanMetadata};
use crate::error::{AppError, AppResult};
use crate::rbac::{self, Role};
use crate::scanner::{self, ScanConfig, ScanMode};
use crate::state::AppState;
use crate::{audit, mailer, settings};
use std::path::Path;
use tauri::{Emitter, State, Window};

#[tauri::command]
pub fn scan_document(
    window: Window,
    state: State<'_, AppState>,
    token: String,
    metadata: ScanMetadata,
) -> AppResult<DocumentDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::Encoder, Role::SuperAdmin])?;
    documents::validate_metadata(&metadata)?;

    let cfg = settings::load(&state.pool)?;
    let scan_cfg = ScanConfig {
        scanner_path: cfg.scanner_path.clone(),
        scanner_profile: cfg.scanner_profile.clone(),
        archive_folder: cfg.archive_folder.clone(),
        driver: scanner::ScanDriver::parse(&cfg.scanner_driver),
        device: cfg.scanner_device.clone(),
        page_size: cfg.scanner_page_size.clone(),
        dpi: cfg.scanner_dpi,
        bit_depth: cfg.scanner_bit_depth.clone(),
        deskew: cfg.scanner_deskew,
    };
    let mode = ScanMode::parse(metadata.scan_mode.as_deref());

    let _ = window.emit(
        "scan://progress",
        match mode {
            ScanMode::Single => "Scanning one page…",
            ScanMode::Batch => "Scanning pages… feed all sheets now.",
            ScanMode::Duplex => "Scanning both sides… feed all sheets now.",
        },
    );
    let result = scanner::run_scan(&scan_cfg, mode)?;
    let _ = window.emit("scan://progress", "Saving document…");

    let file_path = result.file_path.to_string_lossy().to_string();
    let conn = crate::db::conn(&state.pool)?;
    let id = documents::insert_document(
        &conn,
        &file_path,
        &metadata,
        result.page_count,
        session.user_id,
    )?;
    drop(conn);

    audit::log(
        &state.pool,
        Some(session.user_id),
        "document_scanned",
        Some(&id.to_string()),
        Some(&format!(
            "{} ({} page(s))",
            metadata.document_type, result.page_count
        )),
    );

    let _ = window.emit("scan://progress", "Done.");
    documents::get(&state.pool, id, cfg.overdue_hours)
}

#[tauri::command]
pub fn list_documents(
    state: State<'_, AppState>,
    token: String,
    filter: DocFilter,
) -> AppResult<Vec<DocumentDto>> {
    let session = require_session(&state, &token)?;
    let cfg = settings::load(&state.pool)?;
    documents::list(
        &state.pool,
        session.role,
        session.user_id,
        &filter,
        cfg.overdue_hours,
    )
}

#[tauri::command]
pub fn get_document(
    state: State<'_, AppState>,
    token: String,
    id: i64,
) -> AppResult<DocumentDto> {
    let session = require_session(&state, &token)?;
    let cfg = settings::load(&state.pool)?;
    let doc = documents::get(&state.pool, id, cfg.overdue_hours)?;
    // Encoders may only view their own documents.
    if session.role == Role::Encoder && doc.scanned_by != session.user_id {
        return Err(AppError::ErrForbidden);
    }
    Ok(doc)
}

#[tauri::command]
pub fn change_status(
    state: State<'_, AppState>,
    token: String,
    id: i64,
    new_status: String,
) -> AppResult<DocumentDto> {
    let session = require_session(&state, &token)?;
    let next = DocStatus::parse(&new_status)?;

    let conn = crate::db::conn(&state.pool)?;
    let (owner, old_status) = documents::owner_and_status(&conn, id)?;

    // Encoders can only change status of documents they handle.
    if session.role == Role::Encoder && owner != session.user_id {
        return Err(AppError::ErrForbidden);
    }

    documents::apply_status_change(&conn, id, &old_status, next, session.user_id)?;
    drop(conn);

    audit::log(
        &state.pool,
        Some(session.user_id),
        "status_changed",
        Some(&id.to_string()),
        Some(&format!("{old_status} -> {}", next.as_str())),
    );

    let cfg = settings::load(&state.pool)?;
    let doc = documents::get(&state.pool, id, cfg.overdue_hours)?;

    // Archiving is now a separate action, so status changes only optionally notify.
    if cfg.notify_on_any_status {
        let (subject, body) =
            mailer::templates::status_change(&doc.document_type, &doc.sender, next.as_str());
        let _ = mailer::send(&state.pool, Some(id), "status_change", &subject, &body);
    }

    Ok(doc)
}

/// Deliberately archive or unarchive a document. Archiving is the user's choice —
/// not every received document is archived. Sends the archive notification on archive.
#[tauri::command]
pub fn set_archived(
    state: State<'_, AppState>,
    token: String,
    id: i64,
    archived: bool,
) -> AppResult<DocumentDto> {
    let session = require_session(&state, &token)?;

    let conn = crate::db::conn(&state.pool)?;
    let (owner, _status) = documents::owner_and_status(&conn, id)?;
    // Encoders can only archive their own documents.
    if session.role == Role::Encoder && owner != session.user_id {
        return Err(AppError::ErrForbidden);
    }
    documents::set_archived(&conn, id, archived)?;
    drop(conn);

    audit::log(
        &state.pool,
        Some(session.user_id),
        if archived { "document_archived" } else { "document_unarchived" },
        Some(&id.to_string()),
        None,
    );

    let cfg = settings::load(&state.pool)?;
    let doc = documents::get(&state.pool, id, cfg.overdue_hours)?;

    if archived {
        let (subject, body) = mailer::templates::archived(&doc.document_type, &doc.sender);
        let _ = mailer::send(&state.pool, Some(id), "archived", &subject, &body);
    }

    Ok(doc)
}

#[tauri::command]
pub fn delete_document(
    state: State<'_, AppState>,
    token: String,
    id: i64,
    delete_file: bool,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let conn = crate::db::conn(&state.pool)?;
    let path = documents::delete(&conn, id)?;
    drop(conn);

    if delete_file && !path.is_empty() {
        let _ = std::fs::remove_file(&path);
    }

    audit::log(
        &state.pool,
        Some(session.user_id),
        "document_deleted",
        Some(&id.to_string()),
        Some(&format!("file_deleted={delete_file}")),
    );
    Ok(())
}

#[tauri::command]
pub fn open_document(
    state: State<'_, AppState>,
    token: String,
    id: i64,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    let conn = crate::db::conn(&state.pool)?;
    let path = documents::file_path(&conn, id)?;
    drop(conn);

    // Encoders may only open their own documents.
    if session.role == Role::Encoder {
        let conn = crate::db::conn(&state.pool)?;
        let (owner, _) = documents::owner_and_status(&conn, id)?;
        if owner != session.user_id {
            return Err(AppError::ErrForbidden);
        }
    }

    // Safety: only open files inside the configured archive folder.
    let archive = settings::resolved_archive_folder(&state.pool);
    let canonical_archive = Path::new(&archive)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(&archive).to_path_buf());
    let canonical_file = Path::new(&path)
        .canonicalize()
        .map_err(|_| AppError::ErrNotFound("file".into()))?;
    if !canonical_file.starts_with(&canonical_archive) {
        return Err(AppError::ErrForbidden);
    }

    open::open_path(&path)
}

/// Resolve a document's on-disk path, enforcing encoder-own access and that the
/// file lives inside the configured archive folder.
fn safe_document_path(
    state: &AppState,
    session: &crate::auth::Session,
    id: i64,
) -> AppResult<String> {
    let conn = crate::db::conn(&state.pool)?;
    let path = documents::file_path(&conn, id)?;
    if session.role == Role::Encoder {
        let (owner, _) = documents::owner_and_status(&conn, id)?;
        if owner != session.user_id {
            return Err(AppError::ErrForbidden);
        }
    }
    drop(conn);

    let archive = settings::resolved_archive_folder(&state.pool);
    let canonical_archive = Path::new(&archive)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(&archive).to_path_buf());
    let canonical_file = Path::new(&path)
        .canonicalize()
        .map_err(|_| AppError::ErrNotFound("file".into()))?;
    if !canonical_file.starts_with(&canonical_archive) {
        return Err(AppError::ErrForbidden);
    }
    Ok(path)
}

/// Return the document's PDF as base64 for the in-app viewer. Same access rules
/// as `open_document`; no filesystem path is exposed to the frontend.
#[tauri::command]
pub fn read_document_base64(
    state: State<'_, AppState>,
    token: String,
    id: i64,
) -> AppResult<String> {
    let session = require_session(&state, &token)?;
    let path = safe_document_path(&state, &session, id)?;
    let bytes = std::fs::read(&path).map_err(|_| AppError::ErrNotFound("file".into()))?;
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Thin wrapper so the open logic can be swapped/tested.
mod open {
    use crate::error::{AppError, AppResult};

    pub fn open_path(path: &str) -> AppResult<()> {
        // Use the OS default handler via the opener plugin's underlying crate.
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd")
                .args(["/C", "start", "", path])
                .spawn()
                .map_err(|e| AppError::internal(format!("open file: {e}")))?;
            return Ok(());
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = path;
            Err(AppError::ErrInternal("Opening files is only supported on Windows.".into()))
        }
    }
}
