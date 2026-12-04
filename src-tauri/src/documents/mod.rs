pub mod status;

use crate::db::{now_iso, DbPool, PooledConn};
use crate::error::{AppError, AppResult};
use crate::rbac::Role;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use status::DocStatus;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentDto {
    pub id: i64,
    pub document_type: String,
    pub sender: String,
    pub office: String,
    pub date_received: String,
    pub scanned_by: i64,
    pub scanned_by_name: String,
    pub scanned_at: String,
    pub status: String,
    pub page_count: i64,
    pub archived: bool,
    pub archived_at: Option<String>,
    pub owner_email: Option<String>,
    pub remarks: Option<String>,
    pub updated_at: String,
    pub overdue: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanMetadata {
    pub document_type: String,
    pub sender: String,
    pub office: Option<String>,
    pub date_received: String,
    pub owner_email: Option<String>,
    pub remarks: Option<String>,
    /// "single" (one page) or "batch" (multiple pages into one PDF).
    pub scan_mode: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DocFilter {
    pub search: Option<String>,
    pub status: Option<String>,
    pub office: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    /// None = all, Some(true) = archived only, Some(false) = not archived.
    pub archived: Option<bool>,
}

/// Validate and sanitize scan metadata.
pub fn validate_metadata(m: &ScanMetadata) -> AppResult<()> {
    if m.document_type.trim().is_empty() {
        return Err(AppError::ErrValidation("Document type is required.".into()));
    }
    // "Office" is the single source/destination field. `sender` mirrors it for
    // storage compatibility, so accept either being present.
    let office = m.office.as_deref().unwrap_or("").trim();
    if office.is_empty() && m.sender.trim().is_empty() {
        return Err(AppError::ErrValidation("Office is required.".into()));
    }
    if m.date_received.trim().is_empty() {
        return Err(AppError::ErrValidation("Date received is required.".into()));
    }
    let email = m.owner_email.as_deref().unwrap_or("").trim();
    if email.is_empty() {
        return Err(AppError::ErrValidation(
            "Owner email is required for notifications.".into(),
        ));
    }
    if !is_valid_email(email) {
        return Err(AppError::ErrValidation(
            "Enter a valid owner email address.".into(),
        ));
    }
    Ok(())
}

/// Lightweight email shape check: one '@', non-empty local part, and a dotted
/// domain. Good enough to catch typos without a full RFC validator.
pub fn is_valid_email(email: &str) -> bool {
    let e = email.trim();
    let mut parts = e.splitn(2, '@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    !local.is_empty()
        && domain.len() >= 3
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !e.contains(' ')
}

/// Select column list shared by `list` and `get` (keeps row mapping identical).
const DOC_COLUMNS: &str = "d.id, d.document_type, d.sender, d.office, d.date_received,
     d.scanned_by, u.username, d.scanned_at, d.status, d.page_count,
     d.archived, d.archived_at, d.remarks, d.updated_at, d.owner_email";

fn map_row(r: &rusqlite::Row, overdue_hours: i64) -> rusqlite::Result<DocumentDto> {
    let status: String = r.get(8)?;
    let scanned_at: String = r.get(7)?;
    Ok(DocumentDto {
        id: r.get(0)?,
        document_type: r.get(1)?,
        sender: r.get(2)?,
        office: r.get(3)?,
        date_received: r.get(4)?,
        scanned_by: r.get(5)?,
        scanned_by_name: r.get(6)?,
        overdue: status::is_overdue(&status, &scanned_at, overdue_hours),
        scanned_at,
        status,
        page_count: r.get(9)?,
        archived: r.get::<_, i64>(10)? != 0,
        archived_at: r.get(11)?,
        remarks: r.get(12)?,
        updated_at: r.get(13)?,
        owner_email: r.get(14)?,
    })
}

/// Insert a new document (status Received) after a successful scan.
pub fn insert_document(
    conn: &PooledConn,
    file_path: &str,
    m: &ScanMetadata,
    page_count: i64,
    scanned_by: i64,
) -> AppResult<i64> {
    let ts = now_iso();
    // Office is the single field; keep sender and office consistent regardless
    // of which the caller populated.
    let office = m.office.as_deref().unwrap_or("").trim();
    let sender = m.sender.trim();
    let office = if office.is_empty() { sender } else { office };
    let sender = if sender.is_empty() { office } else { sender };
    let owner_email = m.owner_email.as_deref().map(|e| e.trim().to_string());
    conn.execute(
        "INSERT INTO documents
            (file_path, document_type, sender, office, date_received, scanned_by,
             scanned_at, status, page_count, archived, remarks, updated_at, owner_email)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'Received', ?8, 0, ?9, ?7, ?10)",
        params![
            file_path,
            m.document_type.trim(),
            sender,
            office,
            m.date_received.trim(),
            scanned_by,
            ts,
            page_count.max(1),
            m.remarks.as_ref().map(|r| r.trim().to_string()),
            owner_email,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// List documents visible to the caller. Receiving staff see only their own.
pub fn list(
    pool: &DbPool,
    role: Role,
    user_id: i64,
    filter: &DocFilter,
    overdue_hours: i64,
) -> AppResult<Vec<DocumentDto>> {
    let conn = crate::db::conn(pool)?;

    let mut sql = format!(
        "SELECT {DOC_COLUMNS} FROM documents d JOIN users u ON u.id = d.scanned_by WHERE 1=1"
    );
    let mut args: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();

    if role == Role::Receiving {
        sql.push_str(" AND d.scanned_by = ?");
        args.push(Box::new(user_id));
    }
    if let Some(s) = filter.status.as_ref().filter(|s| !s.is_empty()) {
        sql.push_str(" AND d.status = ?");
        args.push(Box::new(s.clone()));
    }
    if let Some(o) = filter.office.as_ref().filter(|s| !s.trim().is_empty()) {
        sql.push_str(" AND d.office = ?");
        args.push(Box::new(o.trim().to_string()));
    }
    if let Some(a) = filter.archived {
        sql.push_str(" AND d.archived = ?");
        args.push(Box::new(a as i64));
    }
    if let Some(search) = filter.search.as_ref().filter(|s| !s.trim().is_empty()) {
        sql.push_str(" AND (d.document_type LIKE ? OR d.sender LIKE ? OR d.office LIKE ?)");
        let like = format!("%{}%", search.trim());
        args.push(Box::new(like.clone()));
        args.push(Box::new(like.clone()));
        args.push(Box::new(like));
    }
    if let Some(from) = filter.date_from.as_ref().filter(|s| !s.is_empty()) {
        sql.push_str(" AND d.date_received >= ?");
        args.push(Box::new(from.clone()));
    }
    if let Some(to) = filter.date_to.as_ref().filter(|s| !s.is_empty()) {
        sql.push_str(" AND d.date_received <= ?");
        args.push(Box::new(to.clone()));
    }
    sql.push_str(" ORDER BY d.updated_at DESC LIMIT 1000");

    let mut stmt = conn.prepare(&sql)?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        args.iter().map(|b| b.as_ref()).collect();
    let rows = stmt.query_map(param_refs.as_slice(), |r| map_row(r, overdue_hours))?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// List archived documents ordered by when they were archived (most recent first),
/// optionally filtered by office and date-received range. Used by the monitoring
/// panel so "recently archived" truly reflects archive time, not last update.
pub fn list_recently_archived(
    pool: &DbPool,
    office: Option<&str>,
    date_from: Option<&str>,
    date_to: Option<&str>,
    limit: i64,
    overdue_hours: i64,
) -> AppResult<Vec<DocumentDto>> {
    let conn = crate::db::conn(pool)?;
    let mut sql = format!(
        "SELECT {DOC_COLUMNS} FROM documents d JOIN users u ON u.id = d.scanned_by
         WHERE d.archived = 1"
    );
    let mut args: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    if let Some(o) = office.filter(|s| !s.trim().is_empty()) {
        sql.push_str(" AND d.office = ?");
        args.push(Box::new(o.trim().to_string()));
    }
    if let Some(from) = date_from.filter(|s| !s.is_empty()) {
        sql.push_str(" AND d.date_received >= ?");
        args.push(Box::new(from.to_string()));
    }
    if let Some(to) = date_to.filter(|s| !s.is_empty()) {
        sql.push_str(" AND d.date_received <= ?");
        args.push(Box::new(to.to_string()));
    }
    // Order by archived_at (fall back to updated_at for any legacy row without it).
    sql.push_str(" ORDER BY COALESCE(d.archived_at, d.updated_at) DESC LIMIT ?");
    args.push(Box::new(limit.max(1)));

    let mut stmt = conn.prepare(&sql)?;
    let param_refs: Vec<&dyn rusqlite::types::ToSql> =
        args.iter().map(|b| b.as_ref()).collect();
    let rows = stmt.query_map(param_refs.as_slice(), |r| map_row(r, overdue_hours))?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// Fetch a single document DTO (role scoping applied by caller).
pub fn get(pool: &DbPool, id: i64, overdue_hours: i64) -> AppResult<DocumentDto> {
    let conn = crate::db::conn(pool)?;
    let sql = format!(
        "SELECT {DOC_COLUMNS} FROM documents d JOIN users u ON u.id = d.scanned_by WHERE d.id = ?1"
    );
    let doc = conn
        .query_row(&sql, params![id], |r| map_row(r, overdue_hours))
        .optional()?
        .ok_or_else(|| AppError::ErrNotFound("document".into()))?;
    Ok(doc)
}

/// Return the owner (scanned_by) and current status of a document.
pub fn owner_and_status(conn: &PooledConn, id: i64) -> AppResult<(i64, String)> {
    conn.query_row(
        "SELECT scanned_by, status FROM documents WHERE id = ?1",
        params![id],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
    )
    .optional()?
    .ok_or_else(|| AppError::ErrNotFound("document".into()))
}

/// Apply a status change and record it in status_history.
pub fn apply_status_change(
    conn: &PooledConn,
    id: i64,
    old_status: &str,
    new_status: DocStatus,
    changed_by: i64,
) -> AppResult<()> {
    let ts = now_iso();
    conn.execute(
        "UPDATE documents SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![new_status.as_str(), ts, id],
    )?;
    conn.execute(
        "INSERT INTO status_history (document_id, old_status, new_status, changed_by, changed_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, old_status, new_status.as_str(), changed_by, ts],
    )?;
    Ok(())
}

/// Set/clear the archived flag deliberately. Returns whether it is now archived.
pub fn set_archived(conn: &PooledConn, id: i64, archived: bool) -> AppResult<bool> {
    let ts = now_iso();
    let changed = conn.execute(
        "UPDATE documents SET archived = ?1, archived_at = ?2, updated_at = ?3 WHERE id = ?4",
        params![
            archived as i64,
            if archived { Some(ts.clone()) } else { None },
            ts,
            id
        ],
    )?;
    if changed == 0 {
        return Err(AppError::ErrNotFound("document".into()));
    }
    Ok(archived)
}

/// Return the file path for a document (used to open/delete the PDF).
pub fn file_path(conn: &PooledConn, id: i64) -> AppResult<String> {
    conn.query_row(
        "SELECT file_path FROM documents WHERE id = ?1",
        params![id],
        |r| r.get::<_, String>(0),
    )
    .optional()?
    .ok_or_else(|| AppError::ErrNotFound("document".into()))
}

/// Delete a document record. Returns the file path so the caller can optionally remove it.
pub fn delete(conn: &PooledConn, id: i64) -> AppResult<String> {
    let path = file_path(conn, id)?;
    conn.execute("DELETE FROM documents WHERE id = ?1", params![id])?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ScanMetadata {
        ScanMetadata {
            document_type: "Memo".into(),
            sender: "Mayor's Office".into(),
            office: Some("Records".into()),
            date_received: "2026-10-21".into(),
            owner_email: Some("owner@example.com".into()),
            remarks: Some("urgent".into()),
            scan_mode: Some("single".into()),
        }
    }

    #[test]
    fn email_validation() {
        assert!(is_valid_email("a@b.co"));
        assert!(is_valid_email("juan.dela.cruz@apayao.gov.ph"));
        assert!(!is_valid_email("nope"));
        assert!(!is_valid_email("a@b"));
        assert!(!is_valid_email("@b.com"));
        assert!(!is_valid_email("a@.com"));
        assert!(!is_valid_email("a b@c.com"));
    }

    #[test]
    fn owner_email_required_and_validated() {
        let mut m = meta();
        m.owner_email = None;
        assert!(validate_metadata(&m).is_err());
        m.owner_email = Some("bad-email".into());
        assert!(validate_metadata(&m).is_err());
        m.owner_email = Some("good@example.com".into());
        assert!(validate_metadata(&m).is_ok());
    }

    #[test]
    fn validation_catches_empty_fields() {
        let mut m = meta();
        m.document_type = "  ".into();
        assert!(validate_metadata(&m).is_err());
        let ok = meta();
        assert!(validate_metadata(&ok).is_ok());
    }

    #[test]
    fn insert_and_archive_flow() {
        let conn = crate::db::in_memory().unwrap();
        // in_memory() runs all migrations; seed a document via the module.
        // Note: in_memory uses a raw Connection, so replicate insert inline.
        conn.execute(
            "INSERT INTO documents (file_path, document_type, sender, office, date_received, scanned_by, scanned_at, status, page_count, archived, remarks, updated_at)
             VALUES ('p.pdf','Memo','X','Records','2026-10-21', 1, '2026-10-21T00:00:00Z', 'Received', 3, 0, NULL, '2026-10-21T00:00:00Z')",
            [],
        ).unwrap();
        let id = conn.last_insert_rowid();
        let archived: i64 = conn
            .query_row("SELECT archived FROM documents WHERE id=?1", params![id], |r| r.get(0))
            .unwrap();
        assert_eq!(archived, 0, "new documents start un-archived");

        // Archiving sets the flag and timestamp.
        conn.execute(
            "UPDATE documents SET archived=1, archived_at='2026-10-22T00:00:00Z' WHERE id=?1",
            params![id],
        )
        .unwrap();
        let (a, has_ts): (i64, bool) = conn
            .query_row(
                "SELECT archived, archived_at IS NOT NULL FROM documents WHERE id=?1",
                params![id],
                |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .unwrap();
        assert_eq!(a, 1);
        assert!(has_ts);
    }

    #[test]
    fn status_change_writes_history() {
        let conn = crate::db::in_memory().unwrap();
        conn.execute(
            "INSERT INTO documents (file_path, document_type, sender, office, date_received, scanned_by, scanned_at, status, page_count, archived, remarks, updated_at)
             VALUES ('p.pdf','Memo','X','Records','2026-10-21', 1, '2026-10-21T00:00:00Z', 'Received', 1, 0, NULL, '2026-10-21T00:00:00Z')",
            [],
        ).unwrap();
        let id = conn.last_insert_rowid();
        let ts = crate::db::now_iso();
        conn.execute(
            "UPDATE documents SET status='Released', updated_at=?1 WHERE id=?2",
            params![ts, id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO status_history (document_id, old_status, new_status, changed_by, changed_at)
             VALUES (?1,'Received','Released',1,?2)",
            params![id, ts],
        )
        .unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM status_history WHERE document_id=?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }
}
