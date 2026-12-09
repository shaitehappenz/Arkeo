pub const SUBJECT_PREFIX: &str = "[Arkeo]";
pub const FOOTER: &str = "Sent by Arkeo - Records & Budget Management, Office of the Provincial Administrator.";

/// Build a subject line with the Arkeo prefix.
pub fn subject(line: &str) -> String {
    format!("{SUBJECT_PREFIX} {line}")
}

/// Build a plain-text email body with the standard footer appended.
pub fn body(main: &str) -> String {
    format!("{main}\n\n---\n{FOOTER}")
}

/// Archived-document notification.
pub fn archived(doc_type: &str, sender: &str) -> (String, String) {
    (
        subject("Document archived"),
        body(&format!(
            "A document has been archived.\n\nType: {doc_type}\nSender: {sender}"
        )),
    )
}

/// Overdue-document notification.
pub fn overdue(doc_type: &str, sender: &str, hours: i64) -> (String, String) {
    (
        subject("Overdue pending document"),
        body(&format!(
            "A pending document has exceeded the {hours}-hour threshold.\n\nType: {doc_type}\nSender: {sender}"
        )),
    )
}

/// Generic status-change notification.
pub fn status_change(doc_type: &str, sender: &str, new_status: &str) -> (String, String) {
    (
        subject("Document status changed"),
        body(&format!(
            "A document status changed to {new_status}.\n\nType: {doc_type}\nSender: {sender}"
        )),
    )
}

/// Test email.
pub fn test() -> (String, String) {
    (
        subject("Test email"),
        body("This is a test message confirming your Gmail configuration works."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_has_prefix() {
        assert!(subject("Hello").starts_with("[Arkeo] "));
    }

    #[test]
    fn body_has_footer() {
        let b = body("content");
        assert!(b.contains(FOOTER));
        assert!(b.starts_with("content"));
    }

    #[test]
    fn archived_template_mentions_fields() {
        let (s, b) = archived("Memo", "Mayor");
        assert!(s.contains("archived"));
        assert!(b.contains("Memo"));
        assert!(b.contains("Mayor"));
        assert!(b.contains(FOOTER));
    }
}
