use crate::commands::auth_cmd::require_session;
use crate::error::AppResult;
use crate::offices::{self, OfficeDto};
use crate::rbac::{self, Role};
use crate::state::AppState;
use crate::audit;
use tauri::State;

/// Any authenticated user can read the active office list (for pickers/filters).
#[tauri::command]
pub fn list_offices(state: State<'_, AppState>, token: String) -> AppResult<Vec<OfficeDto>> {
    let _session = require_session(&state, &token)?;
    offices::list(&state.pool, true)
}

/// Super Admin sees all offices (including inactive) for management.
#[tauri::command]
pub fn list_all_offices(state: State<'_, AppState>, token: String) -> AppResult<Vec<OfficeDto>> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    offices::list(&state.pool, false)
}

#[tauri::command]
pub fn create_office(
    state: State<'_, AppState>,
    token: String,
    name: String,
) -> AppResult<OfficeDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    let office = offices::create(&state.pool, &name)?;
    audit::log(&state.pool, Some(session.user_id), "office_created", Some(&office.name), None);
    Ok(office)
}

#[tauri::command]
pub fn set_office_active(
    state: State<'_, AppState>,
    token: String,
    id: i64,
    active: bool,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    offices::set_active(&state.pool, id, active)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        if active { "office_activated" } else { "office_deactivated" },
        Some(&id.to_string()),
        None,
    );
    Ok(())
}
