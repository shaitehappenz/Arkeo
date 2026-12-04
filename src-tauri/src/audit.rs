use crate::db::{now_iso, DbPool};
use crate::error::AppResult;
use rusqlite::params;
use serde::Serialize;

/// Write an audit entry. Never pass secret values in `details`.
pub fn log(
    pool: &DbPool,
    user_id: Option<i64>,
    action: &str,
    target: Option<&str>,
    details: Option<&str>,
) {
    if let Ok(conn) = crate::db::conn(pool) {
        let _ = conn.execute(
            "INSERT INTO audit_log (user_id, action, target, details, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![user_id, action, target, details, now_iso()],
        );
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditDto {
    pub id: i64,
    pub user_id: Option<i64>,
    pub actor: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub details: Option<String>,
    pub created_at: String,
}

/// List audit entries, optionally filtered by a search term over action/target/actor.
pub fn list(pool: &DbPool, search: Option<&str>) -> AppResult<Vec<AuditDto>> {
    let conn = crate::db::conn(pool)?;
    let mut sql = String::from(
        "SELECT a.id, a.user_id, u.username, a.action, a.target, a.details, a.created_at
         FROM audit_log a LEFT JOIN users u ON u.id = a.user_id WHERE 1=1",
    );
    let mut like: Option<String> = None;
    if let Some(s) = search.filter(|s| !s.trim().is_empty()) {
        sql.push_str(
            " AND (a.action LIKE ?1 OR a.target LIKE ?1 OR u.username LIKE ?1 OR a.details LIKE ?1)",
        );
        like = Some(format!("%{}%", s.trim()));
    }
    sql.push_str(" ORDER BY a.created_at DESC LIMIT 500");

    let mut stmt = conn.prepare(&sql)?;
    let map = |r: &rusqlite::Row| {
        Ok(AuditDto {
            id: r.get(0)?,
            user_id: r.get(1)?,
            actor: r.get(2)?,
            action: r.get(3)?,
            target: r.get(4)?,
            details: r.get(5)?,
            created_at: r.get(6)?,
        })
    };
    let rows = if let Some(l) = like {
        stmt.query_map(params![l], map)?.collect::<Result<_, _>>()?
    } else {
        stmt.query_map([], map)?.collect::<Result<_, _>>()?
    };
    Ok(rows)
}
