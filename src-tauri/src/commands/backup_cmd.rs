use crate::commands::auth_cmd::require_session;
use crate::error::AppResult;
use crate::rbac::{self, Role};
use crate::state::AppState;
use crate::{audit, backup};
use tauri::State;

/// Create a backup. `full = true` produces a migration bundle (DB + all scanned
/// PDFs + manifest) ready to import into the central server. Returns the folder.
#[tauri::command]
pub fn export_backup(state: State<'_, AppState>, token: String, full: bool) -> AppResult<String> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let path = backup::export_backup(&state.pool, full)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        if full { "migration_bundle_exported" } else { "backup_created" },
        Some(&path),
        None,
    );
    Ok(path)
}

/// List available local backups (newest first).
#[tauri::command]
pub fn list_backups(state: State<'_, AppState>, token: String) -> AppResult<Vec<backup::BackupInfo>> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;
    Ok(backup::list_backups())
}

/// Queue a restore of this PC from a backup folder. Takes effect on the next
/// launch (the caller should relaunch). Destructive — Super Admin only.
#[tauri::command]
pub fn restore_backup(state: State<'_, AppState>, token: String, path: String) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    backup::request_restore(&path)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "restore_requested",
        Some(&path),
        None,
    );
    Ok(())
}
