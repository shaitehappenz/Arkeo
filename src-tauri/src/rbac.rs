use crate::auth::Session;
use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    SuperAdmin,
    Admin,
    /// Can scan, see all records, process documents, and use the budget monitor.
    Officer,
    /// Receiving desk: can scan and see only their own scans. Nothing else.
    Receiving,
}

impl Role {
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::SuperAdmin => "SuperAdmin",
            Role::Admin => "Admin",
            Role::Officer => "Officer",
            Role::Receiving => "Receiving",
        }
    }

    pub fn parse(s: &str) -> AppResult<Role> {
        match s {
            "SuperAdmin" => Ok(Role::SuperAdmin),
            "Admin" => Ok(Role::Admin),
            "Officer" => Ok(Role::Officer),
            "Receiving" => Ok(Role::Receiving),
            other => Err(AppError::ErrValidation(format!("unknown role: {other}"))),
        }
    }
}

/// Authoritative permission gate. Returns `ErrForbidden` if the session's role is
/// not in the allowed set.
pub fn require(session: &Session, allowed: &[Role]) -> AppResult<()> {
    if allowed.contains(&session.role) {
        Ok(())
    } else {
        Err(AppError::ErrForbidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Session;
    use std::time::Instant;

    fn session(role: Role) -> Session {
        Session {
            token: "t".into(),
            user_id: 1,
            username: "u".into(),
            role,
            force_pw_change: false,
            last_activity: Instant::now(),
        }
    }

    #[test]
    fn allows_listed_role() {
        let s = session(Role::Admin);
        assert!(require(&s, &[Role::Admin, Role::SuperAdmin]).is_ok());
    }

    #[test]
    fn denies_unlisted_role() {
        let s = session(Role::Receiving);
        assert!(matches!(
            require(&s, &[Role::SuperAdmin]),
            Err(AppError::ErrForbidden)
        ));
    }

    #[test]
    fn role_parse_roundtrip() {
        for r in [Role::SuperAdmin, Role::Admin, Role::Officer, Role::Receiving] {
            assert_eq!(Role::parse(r.as_str()).unwrap(), r);
        }
        assert!(Role::parse("Nope").is_err());
        assert!(Role::parse("Encoder").is_err());
    }
}
