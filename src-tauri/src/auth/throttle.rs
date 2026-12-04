use crate::error::{AppError, AppResult};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Attempt {
    fails: u32,
    locked_until: Option<Instant>,
}

/// Per-username failed-login throttling with temporary lockout.
pub struct ThrottleStore {
    attempts: Mutex<HashMap<String, Attempt>>,
    max_fails: Mutex<u32>,
    cooldown: Mutex<Duration>,
}

impl ThrottleStore {
    pub fn new(max_fails: u32, cooldown: Duration) -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
            max_fails: Mutex::new(max_fails),
            cooldown: Mutex::new(cooldown),
        }
    }

    pub fn configure(&self, max_fails: u32, cooldown: Duration) {
        *self.max_fails.lock().unwrap() = max_fails;
        *self.cooldown.lock().unwrap() = cooldown;
    }

    /// Error if the username is currently locked out.
    pub fn check(&self, username: &str) -> AppResult<()> {
        let mut guard = self.attempts.lock().unwrap();
        if let Some(a) = guard.get_mut(username) {
            if let Some(until) = a.locked_until {
                if Instant::now() < until {
                    let secs = (until - Instant::now()).as_secs() + 1;
                    let mins = (secs + 59) / 60;
                    return Err(AppError::ErrAccountLocked(format!(
                        "Too many failed attempts. Try again in about {mins} minute(s)."
                    )));
                } else {
                    // Lock expired; reset.
                    a.fails = 0;
                    a.locked_until = None;
                }
            }
        }
        Ok(())
    }

    /// Record a failed attempt; lock out when the threshold is reached.
    pub fn record_failure(&self, username: &str) {
        let max = *self.max_fails.lock().unwrap();
        let cooldown = *self.cooldown.lock().unwrap();
        let mut guard = self.attempts.lock().unwrap();
        let a = guard.entry(username.to_string()).or_insert(Attempt {
            fails: 0,
            locked_until: None,
        });
        a.fails += 1;
        if a.fails >= max {
            a.locked_until = Some(Instant::now() + cooldown);
        }
    }

    /// Clear counters after a successful login.
    pub fn record_success(&self, username: &str) {
        self.attempts.lock().unwrap().remove(username);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_after_threshold() {
        let t = ThrottleStore::new(3, Duration::from_secs(60));
        assert!(t.check("u").is_ok());
        t.record_failure("u");
        t.record_failure("u");
        assert!(t.check("u").is_ok(), "two fails below threshold");
        t.record_failure("u");
        assert!(t.check("u").is_err(), "third fail triggers lockout");
    }

    #[test]
    fn success_resets_counter() {
        let t = ThrottleStore::new(2, Duration::from_secs(60));
        t.record_failure("u");
        t.record_success("u");
        t.record_failure("u");
        assert!(t.check("u").is_ok(), "counter reset after success");
    }

    #[test]
    fn lock_expires_after_cooldown() {
        let t = ThrottleStore::new(1, Duration::from_millis(10));
        t.record_failure("u");
        assert!(t.check("u").is_err());
        std::thread::sleep(Duration::from_millis(25));
        assert!(t.check("u").is_ok(), "lock should expire");
    }
}
