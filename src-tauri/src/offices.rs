use crate::db::{now_iso, DbPool};
use crate::error::{AppError, AppResult};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeDto {
    pub id: i64,
    pub name: String,
    pub is_active: bool,
}

/// List offices. `active_only` restricts to active ones (for pickers).
pub fn list(pool: &DbPool, active_only: bool) -> AppResult<Vec<OfficeDto>> {
    let conn = crate::db::conn(pool)?;
    let sql = if active_only {
        "SELECT id, name, is_active FROM offices WHERE is_active = 1 ORDER BY name"
    } else {
        "SELECT id, name, is_active FROM offices ORDER BY name"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(OfficeDto {
            id: r.get(0)?,
            name: r.get(1)?,
            is_active: r.get::<_, i64>(2)? != 0,
        })
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// Create a new office. Rejects blank or duplicate names.
pub fn create(pool: &DbPool, name: &str) -> AppResult<OfficeDto> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::ErrValidation("Office name is required.".into()));
    }
    let conn = crate::db::conn(pool)?;
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM offices WHERE name = ?1 COLLATE NOCASE",
            params![name],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_some() {
        return Err(AppError::ErrConflict("That office already exists.".into()));
    }
    conn.execute(
        "INSERT INTO offices (name, is_active, created_at) VALUES (?1, 1, ?2)",
        params![name, now_iso()],
    )?;
    let id = conn.last_insert_rowid();
    Ok(OfficeDto {
        id,
        name: name.to_string(),
        is_active: true,
    })
}

/// Toggle an office active/inactive (inactive offices are hidden from pickers).
pub fn set_active(pool: &DbPool, id: i64, active: bool) -> AppResult<()> {
    let conn = crate::db::conn(pool)?;
    let changed = conn.execute(
        "UPDATE offices SET is_active = ?1 WHERE id = ?2",
        params![active as i64, id],
    )?;
    if changed == 0 {
        return Err(AppError::ErrNotFound("office".into()));
    }
    Ok(())
}
