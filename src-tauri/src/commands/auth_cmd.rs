use crate::auth::password;
use crate::error::{AppError, AppResult};
use crate::rbac::Role;
use crate::state::AppState;
use crate::{audit, settings};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use tauri::State;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub token: String,
    pub role: Role,
    pub username: String,
    pub force_pw_change: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub role: Role,
    pub is_active: bool,
    pub force_pw_change: bool,
    pub created_at: String,
}

struct UserRow {
    id: i64,
    password_hash: String,
    role: String,
    is_active: bool,
    force_pw_change: bool,
}

fn fetch_user(state: &AppState, username: &str) -> AppResult<Option<UserRow>> {
    let conn = crate::db::conn(&state.pool)?;
    let row = conn
        .query_row(
            "SELECT id, password_hash, role, is_active, force_pw_change
             FROM users WHERE username = ?1",
            params![username],
            |r| {
                Ok(UserRow {
                    id: r.get(0)?,
                    password_hash: r.get(1)?,
                    role: r.get(2)?,
                    is_active: r.get::<_, i64>(3)? != 0,
                    force_pw_change: r.get::<_, i64>(4)? != 0,
                })
            },
        )
        .optional()?;
    Ok(row)
}

#[tauri::command]
pub fn login(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> AppResult<SessionInfo> {
    let username = username.trim().to_string();
    if username.is_empty() || password.is_empty() {
        return Err(AppError::ErrValidation("Enter your username and password.".into()));
    }

    // Throttle check first.
    state.throttle.check(&username)?;

    let user = match fetch_user(&state, &username)? {
        Some(u) => u,
        None => {
            state.throttle.record_failure(&username);
            return Err(AppError::ErrValidation("Incorrect username or password.".into()));
        }
    };

    if !user.is_active {
        return Err(AppError::ErrInactiveAccount);
    }

    if !password::verify_password(&user.password_hash, &password) {
        state.throttle.record_failure(&username);
        audit::log(&state.pool, Some(user.id), "login_failed", Some(&username), None);
        return Err(AppError::ErrValidation("Incorrect username or password.".into()));
    }

    state.throttle.record_success(&username);
    let role = Role::parse(&user.role)?;
    let token = state
        .sessions
        .create(user.id, username.clone(), role, user.force_pw_change);

    audit::log(&state.pool, Some(user.id), "login", Some(&username), None);

    Ok(SessionInfo {
        token,
        role,
        username,
        force_pw_change: user.force_pw_change,
    })
}

#[tauri::command]
pub fn logout(state: State<'_, AppState>, token: String) -> AppResult<()> {
    if let Ok(session) = state.sessions.validate(&token) {
        audit::log(&state.pool, Some(session.user_id), "logout", Some(&session.username), None);
    }
    state.sessions.remove(&token);
    Ok(())
}

#[tauri::command]
pub fn lock_session(state: State<'_, AppState>, token: String) -> AppResult<()> {
    state.sessions.remove(&token);
    Ok(())
}

#[tauri::command]
pub fn current_user(state: State<'_, AppState>, token: String) -> AppResult<UserInfo> {
    let session = state.sessions.validate(&token)?;
    let conn = crate::db::conn(&state.pool)?;
    let info = conn.query_row(
        "SELECT id, username, role, is_active, force_pw_change, created_at
         FROM users WHERE id = ?1",
        params![session.user_id],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
                r.get::<_, i64>(4)? != 0,
                r.get::<_, String>(5)?,
            ))
        },
    )?;
    Ok(UserInfo {
        id: info.0,
        username: info.1,
        role: Role::parse(&info.2)?,
        is_active: info.3,
        force_pw_change: info.4,
        created_at: info.5,
    })
}

#[tauri::command]
pub fn change_password(
    state: State<'_, AppState>,
    token: String,
    old_password: String,
    new_password: String,
) -> AppResult<()> {
    let session = state.sessions.validate(&token)?;
    password::validate_policy(&new_password)?;

    let conn = crate::db::conn(&state.pool)?;
    let current_hash: String = conn.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        params![session.user_id],
        |r| r.get(0),
    )?;

    if !password::verify_password(&current_hash, &old_password) {
        return Err(AppError::ErrValidation("Current password is incorrect.".into()));
    }

    let new_hash = password::hash_password(&new_password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, force_pw_change = 0 WHERE id = ?2",
        params![new_hash, session.user_id],
    )?;

    state.sessions.clear_force_flag(&token);
    audit::log(&state.pool, Some(session.user_id), "password_changed", Some(&session.username), None);
    Ok(())
}

/// Shared helper for other command modules: resolve a session from a token.
pub fn require_session(
    state: &AppState,
    token: &str,
) -> AppResult<crate::auth::Session> {
    state.sessions.validate(token)
}

/// Apply current idle-timeout setting to the live session store (after settings save).
pub fn sync_idle_timeout(state: &AppState) -> AppResult<()> {
    let cfg = settings::load(&state.pool)?;
    state
        .sessions
        .set_idle_timeout(std::time::Duration::from_secs(
            (cfg.idle_timeout_minutes * 60) as u64,
        ));
    Ok(())
}
