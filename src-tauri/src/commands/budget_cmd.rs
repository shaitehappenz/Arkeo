use crate::audit;
use crate::budget::{self, BudgetDto, BudgetOverviewDto, BudgetTransactionDto};
use crate::commands::auth_cmd::require_session;
use crate::error::AppResult;
use crate::rbac::{self, Role};
use crate::state::AppState;
use tauri::State;

/// Office-wide budget overview (summary totals + every budget). Any authenticated user.
#[tauri::command]
pub fn budget_overview(
    state: State<'_, AppState>,
    token: String,
) -> AppResult<BudgetOverviewDto> {
    let _session = require_session(&state, &token)?;
    let c = crate::db::conn(&state.pool)?;
    budget::list_overview(&c)
}

/// A single budget with its computed balance. Any authenticated user.
#[tauri::command]
pub fn get_budget(state: State<'_, AppState>, token: String, id: i64) -> AppResult<BudgetDto> {
    let _session = require_session(&state, &token)?;
    let c = crate::db::conn(&state.pool)?;
    budget::get(&c, id)
}

/// A budget's transactions (records view), newest first. Any authenticated user.
#[tauri::command]
pub fn list_budget_transactions(
    state: State<'_, AppState>,
    token: String,
    budget_id: i64,
) -> AppResult<Vec<BudgetTransactionDto>> {
    let _session = require_session(&state, &token)?;
    let c = crate::db::conn(&state.pool)?;
    budget::list_transactions(&c, budget_id)
}

#[tauri::command]
pub fn create_budget(
    state: State<'_, AppState>,
    token: String,
    title: String,
    description: Option<String>,
    initial_amount: i64,
) -> AppResult<BudgetDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::Encoder, Role::Admin, Role::SuperAdmin])?;
    let c = crate::db::conn(&state.pool)?;
    let budget = budget::create(&c, &title, description.as_deref(), initial_amount, session.user_id)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "budget_created",
        Some(&budget.id.to_string()),
        Some(&budget.title),
    );
    Ok(budget)
}

#[tauri::command]
pub fn update_budget(
    state: State<'_, AppState>,
    token: String,
    id: i64,
    title: String,
    description: Option<String>,
) -> AppResult<BudgetDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::Encoder, Role::Admin, Role::SuperAdmin])?;
    let c = crate::db::conn(&state.pool)?;
    let budget = budget::update(&c, id, &title, description.as_deref())?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "budget_updated",
        Some(&id.to_string()),
        None,
    );
    Ok(budget)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn add_budget_transaction(
    state: State<'_, AppState>,
    token: String,
    budget_id: i64,
    kind: String,
    amount: i64,
    txn_date: Option<String>,
    particulars: String,
    payee: Option<String>,
    category: Option<String>,
    reference: Option<String>,
) -> AppResult<BudgetDto> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::Encoder, Role::Admin, Role::SuperAdmin])?;
    let mut c = crate::db::conn(&state.pool)?;
    let budget = budget::add_transaction(
        &mut c,
        budget_id,
        &kind,
        amount,
        txn_date.as_deref(),
        &particulars,
        payee.as_deref(),
        category.as_deref(),
        reference.as_deref(),
        session.user_id,
    )?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "budget_tx_added",
        Some(&budget_id.to_string()),
        Some(&format!("{kind} {amount}")),
    );
    Ok(budget)
}

#[tauri::command]
pub fn delete_budget(state: State<'_, AppState>, token: String, id: i64) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    let c = crate::db::conn(&state.pool)?;
    budget::delete(&c, id)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "budget_deleted",
        Some(&id.to_string()),
        None,
    );
    Ok(())
}

#[tauri::command]
pub fn delete_budget_transaction(
    state: State<'_, AppState>,
    token: String,
    id: i64,
) -> AppResult<()> {
    let session = require_session(&state, &token)?;
    rbac::require(&session, &[Role::SuperAdmin])?;
    let c = crate::db::conn(&state.pool)?;
    budget::delete_transaction(&c, id)?;
    audit::log(
        &state.pool,
        Some(session.user_id),
        "budget_tx_deleted",
        Some(&id.to_string()),
        None,
    );
    Ok(())
}
