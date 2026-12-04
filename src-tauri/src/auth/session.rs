use crate::error::{AppError, AppResult};
use crate::rbac::Role;
use rand::RngCore;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A live authenticated session. Stored in memory only (desktop single-user app).
#[derive(Clone)]
pub struct Session {
    pub token: String,
    pub user_id: i64,
    pub username: String,
    pub role: Role,
    pub force_pw_change: bool,
    pub last_activity: Instant,
}

/// In-memory session store with idle expiry.
pub struct SessionStore {
    sessions: Mutex<HashMap<String, Session>>,
    idle_timeout: Mutex<Duration>,
}

impl SessionStore {
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            idle_timeout: Mutex::new(idle_timeout),
        }
    }

    pub fn set_idle_timeout(&self, d: Duration) {
        *self.idle_timeout.lock().unwrap() = d;
    }

    fn idle_timeout(&self) -> Duration {
        *self.idle_timeout.lock().unwrap()
    }

    /// Create a session for a user, returning the new token.
    pub fn create(
        &self,
        user_id: i64,
        username: String,
        role: Role,
        force_pw_change: bool,
    ) -> String {
        let token = generate_token();
        let session = Session {
            token: token.clone(),
            user_id,
            username,
            role,
            force_pw_change,
            last_activity: Instant::now(),
        };
        self.sessions
            .lock()
            .unwrap()
            .insert(token.clone(), session);
        token
    }

    /// Validate a token: must exist and not be idle-expired. Refreshes activity.
    pub fn validate(&self, token: &str) -> AppResult<Session> {
        let timeout = self.idle_timeout();
        let mut guard = self.sessions.lock().unwrap();
        let session = guard.get_mut(token).ok_or(AppError::ErrUnauthorized)?;
        if session.last_activity.elapsed() > timeout {
            guard.remove(token);
            return Err(AppError::ErrUnauthorized);
        }
        session.last_activity = Instant::now();
        Ok(session.clone())
    }

    /// Clear the force-password-change flag on an active session.
    pub fn clear_force_flag(&self, token: &str) {
        if let Some(s) = self.sessions.lock().unwrap().get_mut(token) {
            s.force_pw_change = false;
        }
    }

    /// Remove a session (logout / lock).
    pub fn remove(&self, token: &str) {
        self.sessions.lock().unwrap().remove(token);
    }
}

fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_validate() {
        let store = SessionStore::new(Duration::from_secs(60));
        let token = store.create(1, "admin".into(), Role::SuperAdmin, false);
        let s = store.validate(&token).unwrap();
        assert_eq!(s.user_id, 1);
        assert_eq!(s.role, Role::SuperAdmin);
    }

    #[test]
    fn invalid_token_is_unauthorized() {
        let store = SessionStore::new(Duration::from_secs(60));
        assert!(store.validate("nope").is_err());
    }

    #[test]
    fn idle_expiry_invalidates() {
        let store = SessionStore::new(Duration::from_millis(5));
        let token = store.create(1, "admin".into(), Role::Admin, false);
        std::thread::sleep(Duration::from_millis(20));
        assert!(store.validate(&token).is_err());
    }

    #[test]
    fn logout_removes_session() {
        let store = SessionStore::new(Duration::from_secs(60));
        let token = store.create(1, "admin".into(), Role::Officer, false);
        store.remove(&token);
        assert!(store.validate(&token).is_err());
    }

    #[test]
    fn tokens_are_unique() {
        let store = SessionStore::new(Duration::from_secs(60));
        let a = store.create(1, "a".into(), Role::Admin, false);
        let b = store.create(2, "b".into(), Role::Admin, false);
        assert_ne!(a, b);
    }
}
