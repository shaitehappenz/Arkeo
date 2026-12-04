use crate::auth::password;
use crate::commands::auth_cmd::{require_session, UserInfo};
use crate::error::{AppError, AppResult};
use crate::rbac::{self, Role};
use crate::state::AppState;
use crate::audit;
use rusqlite::{params, OptionalExtension};
use tauri::State;

fn row_to_user(r: &rusqlite::Row) -> rusqlite::Result<(i64, String, String, bool, bool, String)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get::<_, i64>(3)? != 0,
        r.get::<_, i64>(4)? != 0,
        r.get(5)?,
    ))
}

fn to_info(t: (i64, String, String, bool, bool, String)) -> AppResult<UserInfo> {
    Ok(UserInfo {
        id: t.0,
        username: t.1,
        role: Role::parse(&t.2)?,
        is_active: t.3,
        force_pw_change: t.4,
        created_at: t.5,
    })
}

fn count_active_super_admins(state: &AppState) -> AppResult<i64> {
    let conn = crate::db::conn(&state.pool)?;
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM users WHERE role = 'SuperAdmin' AND is_active = 1",
        [],
        |r| r.get(0),
    )?)
}

#[tauri::command]
pub fn list_users(state: State<'_, AppState>, token: String) -> AppResult<Vec<UserInfo>> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let conn = crate::db::conn(&state.pool)?;
    let mut stmt = conn.prepare(
        "SELECT id, username, role, is_active, force_pw_change, created_at
         FROM users ORDER BY username",
    )?;
    let rows = stmt.query_map([], row_to_user)?;
    let mut out = Vec::new();
    for r in rows {
        out.push(to_info(r?)?);
    }
    Ok(out)
}

#[tauri::command]
pub fn create_user(
    state: State<'_, AppState>,
    token: String,
    username: String,
    password: String,
    role: String,
) -> AppResult<UserInfo> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let username = username.trim().to_string();
    if username.is_empty() {
        return Err(AppError::ErrValidation("Username is required.".into()));
    }
    let role = Role::parse(&role)?;
    password::validate_policy(&password)?;

    let conn = crate::db::conn(&state.pool)?;
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            params![username],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_some() {
        return Err(AppError::ErrConflict("Username already exists.".into()));
    }

    let hash = password::hash_password(&password)?;
    conn.execute(
        "INSERT INTO users (username, password_hash, role, is_active, force_pw_change, created_at)
         VALUES (?1, ?2, ?3, 1, 1, ?4)",
        params![username, hash, role.as_str(), crate::db::now_iso()],
    )?;
    let id = conn.last_insert_rowid();

    audit::log(&state.pool, Some(session.user_id), "user_created", Some(&username), Some(role.as_str()));

    let t = conn.query_row(
        "SELECT id, username, role, is_active, force_pw_change, created_at FROM users WHERE id = ?1",
        params![id],
        row_to_user,
    )?;
    to_info(t)
}

#[tauri::command]
pub fn update_user(
    state: State<'_, AppState>,
    token: String,
    user_id: i64,
    role: Option<String>,
    is_active: Option<bool>,
) -> AppResult<UserInfo> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;

    let conn = crate::db::conn(&state.pool)?;
    let current = conn
        .query_row(
            "SELECT role, is_active FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0)),
        )
        .optional()?
        .ok_or_else(|| AppError::ErrNotFound("user".into()))?;

    let new_role = match &role {
        Some(r) => Role::parse(r)?,
        None => Role::parse(&current.0)?,
    };
    let new_active = is_active.unwrap_or(current.1);

    // Protect the last active Super Admin from being demoted or deactivated.
    let was_super = current.0 == "SuperAdmin" && current.1;
    let still_super = new_role == Role::SuperAdmin && new_active;
    if was_super && !still_super && count_active_super_admins(&state)? <= 1 {
        return Err(AppError::ErrValidation(
            "Cannot demote or deactivate the last active Super Admin.".into(),
        ));
    }

    conn.execute(
        "UPDATE users SET role = ?1, is_active = ?2 WHERE id = ?3",
        params![new_role.as_str(), new_active as i64, user_id],
    )?;

    audit::log(
        &state.pool,
        Some(session.user_id),
        "user_updated",
        Some(&user_id.to_string()),
        Some(&format!("role={}, active={}", new_role.as_str(), new_active)),
    );

    let t = conn.query_row(
        "SELECT id, username, role, is_active, force_pw_change, created_at FROM users WHERE id = ?1",
        params![user_id],
        row_to_user,
    )?;
    to_info(t)
}

#[tauri::command]
pub fn reset_password(
    state: State<'_, AppState>,
    token: String,
    user_id: i64,
    new_password: String,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    password::validate_policy(&new_password)?;

    let conn = crate::db::conn(&state.pool)?;
    let hash = password::hash_password(&new_password)?;
    let changed = conn.execute(
        "UPDATE users SET password_hash = ?1, force_pw_change = 1 WHERE id = ?2",
        params![hash, user_id],
    )?;
    if changed == 0 {
        return Err(AppError::ErrNotFound("user".into()));
    }

    audit::log(&state.pool, Some(session.user_id), "password_reset", Some(&user_id.to_string()), None);
    Ok(())
}
