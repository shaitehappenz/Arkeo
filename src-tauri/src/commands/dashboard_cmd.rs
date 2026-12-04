use crate::commands::auth_cmd::require_session;
use crate::documents::{self, DocFilter, DocumentDto};
use crate::error::AppResult;
use crate::rbac::{self, Role};
use crate::settings;
use crate::state::AppState;
use serde::Serialize;
use std::collections::HashMap;
use tauri::State;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    pub action: String,
    pub target: Option<String>,
    pub actor: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardDto {
    pub counts_by_status: HashMap<String, i64>,
    pub overdue_count: i64,
    pub total: i64,
    pub recent_activity: Vec<ActivityItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoringDto {
    pub overdue_pending: Vec<DocumentDto>,
    pub recently_archived: Vec<DocumentDto>,
}

/// All routing statuses, in display order.
const STATUSES: &[&str] = &["Received", "Pending", "For Approval", "Released", "Returned"];

#[tauri::command]
pub fn dashboard_summary(state: State<'_, AppState>, token: String) -> AppResult<DashboardDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let cfg = settings::load(&state.pool)?;
    let conn = crate::db::conn(&state.pool)?;

    let mut counts: HashMap<String, i64> = HashMap::new();
    for s in STATUSES {
        counts.insert((*s).to_string(), 0);
    }
    {
        let mut stmt =
            conn.prepare("SELECT status, COUNT(*) FROM documents GROUP BY status")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (s, c) = row?;
            counts.insert(s, c);
        }
    }

    let total: i64 = counts.values().sum();

    // Overdue count: in-process documents (Received or Pending) past the threshold.
    let overdue_count = {
        let mut stmt = conn.prepare(
            "SELECT status, scanned_at FROM documents WHERE status IN ('Received','Pending')",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut n = 0i64;
        for row in rows {
            let (status, scanned_at) = row?;
            if documents::status::is_overdue(&status, &scanned_at, cfg.overdue_hours) {
                n += 1;
            }
        }
        n
    };

    let recent_activity = {
        let mut stmt = conn.prepare(
            "SELECT a.action, a.target, u.username, a.created_at
             FROM audit_log a LEFT JOIN users u ON u.id = a.user_id
             ORDER BY a.created_at DESC LIMIT 12",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(ActivityItem {
                action: r.get(0)?,
                target: r.get(1)?,
                actor: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };

    Ok(DashboardDto {
        counts_by_status: counts,
        overdue_count,
        total,
        recent_activity,
    })
}

/// Monitoring panel with optional filters by date range, status, and office.
#[tauri::command]
pub fn monitoring_panel(
    state: State<'_, AppState>,
    token: String,
    filter: Option<DocFilter>,
) -> AppResult<MonitoringDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin, Role::Admin])?;

    let cfg = settings::load(&state.pool)?;
    let f = filter.unwrap_or_default();

    // Overdue in-process: Received/Pending matching the filter, keep overdue ones.
    // If the user picked a specific status that isn't in-process, this list is empty.
    let in_process_status = match f.status.as_deref() {
        Some("Received") => vec!["Received"],
        Some("Pending") => vec!["Pending"],
        Some(_) => vec![],               // a non-in-process status was chosen
        None => vec!["Received", "Pending"],
    };
    let mut overdue_pending: Vec<DocumentDto> = Vec::new();
    for st in in_process_status {
        let rows = documents::list(
            &state.pool,
            Role::Admin,
            session.user_id,
            &DocFilter {
                status: Some(st.into()),
                office: f.office.clone(),
                date_from: f.date_from.clone(),
                date_to: f.date_to.clone(),
                ..Default::default()
            },
            cfg.overdue_hours,
        )?;
        overdue_pending.extend(rows.into_iter().filter(|d| d.overdue));
    }

    // Recently archived: archived documents ordered by archive time (not last update).
    let archived = documents::list_recently_archived(
        &state.pool,
        f.office.as_deref(),
        f.date_from.as_deref(),
        f.date_to.as_deref(),
        20,
        cfg.overdue_hours,
    )?;

    Ok(MonitoringDto {
        overdue_pending,
        recently_archived: archived,
    })
}
