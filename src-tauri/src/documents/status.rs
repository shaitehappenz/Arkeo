use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};

/// Routing lifecycle of a document. Archiving is a SEPARATE flag, not a status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocStatus {
    Received,
    Pending,
    ForApproval,
    Released,
    Returned,
}

impl DocStatus {
    /// Canonical string stored in the database (matches the CHECK constraint).
    pub fn as_str(&self) -> &'static str {
        match self {
            DocStatus::Received => "Received",
            DocStatus::Pending => "Pending",
            DocStatus::ForApproval => "For Approval",
            DocStatus::Released => "Released",
            DocStatus::Returned => "Returned",
        }
    }

    pub fn parse(s: &str) -> AppResult<DocStatus> {
        match s {
            "Received" => Ok(DocStatus::Received),
            "Pending" => Ok(DocStatus::Pending),
            "For Approval" => Ok(DocStatus::ForApproval),
            "Released" => Ok(DocStatus::Released),
            "Returned" => Ok(DocStatus::Returned),
            other => Err(AppError::ErrValidation(format!("unknown status: {other}"))),
        }
    }
}

/// Statuses that can go overdue: a document still in-process (Received or Pending)
/// that has aged past the configured threshold.
pub fn is_overdue(status: &str, scanned_at_iso: &str, overdue_hours: i64) -> bool {
    if status != "Received" && status != "Pending" {
        return false;
    }
    let scanned = match chrono::DateTime::parse_from_rfc3339(scanned_at_iso) {
        Ok(dt) => dt.with_timezone(&chrono::Utc),
        Err(_) => return false,
    };
    let age = chrono::Utc::now().signed_duration_since(scanned);
    age.num_hours() >= overdue_hours
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_parse_roundtrip() {
        for s in [
            DocStatus::Received,
            DocStatus::Pending,
            DocStatus::ForApproval,
            DocStatus::Released,
            DocStatus::Returned,
        ] {
            assert_eq!(DocStatus::parse(s.as_str()).unwrap(), s);
        }
        assert!(DocStatus::parse("Bogus").is_err());
    }

    #[test]
    fn for_approval_has_space_in_canonical_string() {
        assert_eq!(DocStatus::ForApproval.as_str(), "For Approval");
    }

    #[test]
    fn received_and_pending_can_be_overdue() {
        let old = (chrono::Utc::now() - chrono::Duration::hours(48)).to_rfc3339();
        assert!(is_overdue("Received", &old, 24));
        assert!(is_overdue("Pending", &old, 24));
        assert!(!is_overdue("Released", &old, 24));
        assert!(!is_overdue("For Approval", &old, 24));
        assert!(!is_overdue("Returned", &old, 24));
    }

    #[test]
    fn recent_pending_not_overdue() {
        let recent = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
        assert!(!is_overdue("Pending", &recent, 24));
    }

    #[test]
    fn exactly_at_threshold_is_overdue() {
        let at = (chrono::Utc::now() - chrono::Duration::hours(24)).to_rfc3339();
        assert!(is_overdue("Received", &at, 24));
    }
}
