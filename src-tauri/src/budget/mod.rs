use crate::db::now_iso;
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;

/// Sane centavo ceiling: ₱10,000,000,000.00. Guards against absurd inputs and
/// keeps all arithmetic well inside i64.
const MAX_CENTAVOS: i64 = 1_000_000_000_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetDto {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
    pub initial_amount: i64,
    pub total_supplemented: i64,
    pub total_spent: i64,
    pub balance: i64,
    pub health: String,
    pub created_by: i64,
    pub created_by_name: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetTransactionDto {
    pub id: i64,
    pub budget_id: i64,
    pub kind: String,
    pub amount: i64,
    pub signed_amount: i64,
    /// Voucher/transaction date (YYYY-MM-DD).
    pub txn_date: String,
    pub particulars: String,
    pub payee: Option<String>,
    pub category: Option<String>,
    pub reference: Option<String>,
    pub created_by: i64,
    pub created_by_name: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetSummaryDto {
    /// Sum of each budget's original fund (initial amount), excluding supplements.
    pub total_original: i64,
    pub total_supplemented: i64,
    pub total_spent: i64,
    pub total_remaining: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetOverviewDto {
    pub summary: BudgetSummaryDto,
    pub budgets: Vec<BudgetDto>,
}

// --- Pure helpers (unit-testable without a DB) ---

/// Authoritative balance: allocation plus supplements minus deductions.
pub fn compute_balance(initial: i64, supplemented: i64, spent: i64) -> i64 {
    initial + supplemented - spent
}

/// "empty" if balance <= 0; "low" if balance is in (0, 25%] of a positive
/// allocation; otherwise "healthy". Zero allocation with a positive balance
/// (from supplements) is "healthy". i128 avoids overflow at the ceiling.
pub fn classify_health(initial: i64, balance: i64) -> &'static str {
    if balance <= 0 {
        "empty"
    } else if initial > 0 && (balance as i128) * 4 <= (initial as i128) {
        "low"
    } else {
        "healthy"
    }
}

/// Amount must be strictly positive and within the centavo ceiling.
pub fn validate_amount(centavos: i64) -> AppResult<()> {
    if centavos <= 0 {
        return Err(AppError::ErrValidation(
            "Amount must be greater than zero.".into(),
        ));
    }
    if centavos > MAX_CENTAVOS {
        return Err(AppError::ErrValidation("Amount is too large.".into()));
    }
    Ok(())
}

/// Normalize a transaction kind to its canonical form, rejecting anything else.
pub fn parse_kind(s: &str) -> AppResult<&'static str> {
    match s {
        "SUPPLEMENT" => Ok("SUPPLEMENT"),
        "DEDUCTION" => Ok("DEDUCTION"),
        other => Err(AppError::ErrValidation(format!(
            "unknown transaction kind: {other}"
        ))),
    }
}

/// Format integer centavos as a peso string with thousands separators and
/// exactly 2 decimals, e.g. peso(123456) == "₱1,234.56", peso(0) == "₱0.00".
/// Pure and float-free; used only to build the human-readable deduction
/// validation message.
pub fn peso(centavos: i64) -> String {
    let neg = centavos < 0;
    let abs = (centavos as i128).unsigned_abs();
    let pesos = abs / 100;
    let cents = abs % 100;
    let digits = pesos.to_string();
    let mut grouped = String::new();
    let len = digits.len();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}₱{}.{:02}", if neg { "-" } else { "" }, grouped, cents)
}

// --- Validation helpers for free-text fields ---

fn validate_title(title: &str) -> AppResult<String> {
    let t = title.trim();
    if t.is_empty() {
        return Err(AppError::ErrValidation("Budget title is required.".into()));
    }
    if t.chars().count() > 120 {
        return Err(AppError::ErrValidation(
            "Budget title is too long (max 120 characters).".into(),
        ));
    }
    Ok(t.to_string())
}

fn validate_description(description: Option<&str>) -> AppResult<Option<String>> {
    let d = description.unwrap_or("").trim();
    if d.is_empty() {
        return Ok(None);
    }
    if d.chars().count() > 500 {
        return Err(AppError::ErrValidation(
            "Description is too long (max 500 characters).".into(),
        ));
    }
    Ok(Some(d.to_string()))
}

fn validate_particulars(particulars: &str) -> AppResult<String> {
    let p = particulars.trim();
    if p.is_empty() {
        return Err(AppError::ErrValidation("Particulars are required.".into()));
    }
    if p.chars().count() > 255 {
        return Err(AppError::ErrValidation(
            "Particulars are too long (max 255 characters).".into(),
        ));
    }
    Ok(p.to_string())
}

fn validate_reference(reference: Option<&str>) -> AppResult<Option<String>> {
    let r = reference.unwrap_or("").trim();
    if r.is_empty() {
        return Ok(None);
    }
    if r.chars().count() > 120 {
        return Err(AppError::ErrValidation(
            "Reference is too long (max 120 characters).".into(),
        ));
    }
    Ok(Some(r.to_string()))
}

fn validate_payee(payee: Option<&str>) -> AppResult<Option<String>> {
    let p = payee.unwrap_or("").trim();
    if p.is_empty() {
        return Ok(None);
    }
    if p.chars().count() > 120 {
        return Err(AppError::ErrValidation(
            "Payee is too long (max 120 characters).".into(),
        ));
    }
    Ok(Some(p.to_string()))
}

fn validate_category(category: Option<&str>) -> AppResult<Option<String>> {
    let c = category.unwrap_or("").trim();
    if c.is_empty() {
        return Ok(None);
    }
    if c.chars().count() > 80 {
        return Err(AppError::ErrValidation(
            "Category is too long (max 80 characters).".into(),
        ));
    }
    Ok(Some(c.to_string()))
}

/// Normalize the transaction date to YYYY-MM-DD. Empty input defaults to today
/// (UTC date portion of now_iso). A provided value is validated for the basic
/// YYYY-MM-DD shape.
fn normalize_txn_date(txn_date: Option<&str>) -> AppResult<String> {
    let d = txn_date.unwrap_or("").trim();
    if d.is_empty() {
        return Ok(now_iso().chars().take(10).collect());
    }
    let ok = d.len() == 10
        && d.as_bytes()[4] == b'-'
        && d.as_bytes()[7] == b'-'
        && d.chars().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    if !ok {
        return Err(AppError::ErrValidation(
            "Transaction date must be in YYYY-MM-DD format.".into(),
        ));
    }
    Ok(d.to_string())
}

// --- DB functions (connection-typed for testability) ---

/// Shared aggregate column list (balance/health computed in Rust from the sums).
const BUDGET_COLUMNS: &str = "b.id, b.title, b.description, b.initial_amount, b.created_by,
     u.username, b.created_at, b.updated_at,
     COALESCE(SUM(CASE WHEN t.kind='SUPPLEMENT' THEN t.amount END), 0) AS supplemented,
     COALESCE(SUM(CASE WHEN t.kind='DEDUCTION'  THEN t.amount END), 0) AS spent";

fn map_budget_row(r: &rusqlite::Row) -> rusqlite::Result<BudgetDto> {
    let initial_amount: i64 = r.get(3)?;
    let total_supplemented: i64 = r.get(8)?;
    let total_spent: i64 = r.get(9)?;
    let balance = compute_balance(initial_amount, total_supplemented, total_spent);
    let health = classify_health(initial_amount, balance).to_string();
    Ok(BudgetDto {
        id: r.get(0)?,
        title: r.get(1)?,
        description: r.get(2)?,
        initial_amount,
        total_supplemented,
        total_spent,
        balance,
        health,
        created_by: r.get(4)?,
        created_by_name: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

/// Create a budget. `initial_amount` is fixed at creation (immutable afterward).
pub fn create(
    conn: &Connection,
    title: &str,
    description: Option<&str>,
    initial_amount: i64,
    created_by: i64,
) -> AppResult<BudgetDto> {
    let title = validate_title(title)?;
    let description = validate_description(description)?;
    if initial_amount < 0 {
        return Err(AppError::ErrValidation(
            "Allocation cannot be negative.".into(),
        ));
    }
    if initial_amount > MAX_CENTAVOS {
        return Err(AppError::ErrValidation("Allocation is too large.".into()));
    }
    let ts = now_iso();
    conn.execute(
        "INSERT INTO budgets (title, description, initial_amount, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![title, description, initial_amount, created_by, ts],
    )?;
    let id = conn.last_insert_rowid();
    get(conn, id)
}

/// Update a budget's title/description only (allocation is immutable).
pub fn update(
    conn: &Connection,
    id: i64,
    title: &str,
    description: Option<&str>,
) -> AppResult<BudgetDto> {
    let title = validate_title(title)?;
    let description = validate_description(description)?;
    let changed = conn.execute(
        "UPDATE budgets SET title = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
        params![title, description, now_iso(), id],
    )?;
    if changed == 0 {
        return Err(AppError::ErrNotFound("budget".into()));
    }
    get(conn, id)
}

/// Office-wide overview: every budget with computed balance/health, plus folded totals.
pub fn list_overview(conn: &Connection) -> AppResult<BudgetOverviewDto> {
    let sql = format!(
        "SELECT {BUDGET_COLUMNS}
         FROM budgets b
         JOIN users u ON u.id = b.created_by
         LEFT JOIN budget_transactions t ON t.budget_id = b.id
         GROUP BY b.id
         ORDER BY b.created_at DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], map_budget_row)?;
    let budgets: Vec<BudgetDto> = rows.collect::<Result<_, _>>()?;

    let mut summary = BudgetSummaryDto {
        total_original: 0,
        total_supplemented: 0,
        total_spent: 0,
        total_remaining: 0,
    };
    for b in &budgets {
        summary.total_original += b.initial_amount;
        summary.total_supplemented += b.total_supplemented;
        summary.total_spent += b.total_spent;
        summary.total_remaining += b.balance;
    }

    Ok(BudgetOverviewDto { summary, budgets })
}

/// Fetch a single budget with its computed balance/health.
pub fn get(conn: &Connection, id: i64) -> AppResult<BudgetDto> {
    let sql = format!(
        "SELECT {BUDGET_COLUMNS}
         FROM budgets b
         JOIN users u ON u.id = b.created_by
         LEFT JOIN budget_transactions t ON t.budget_id = b.id
         WHERE b.id = ?1
         GROUP BY b.id"
    );
    conn.query_row(&sql, params![id], map_budget_row)
        .optional()?
        .ok_or_else(|| AppError::ErrNotFound("budget".into()))
}

/// List a budget's transactions newest first, with signed amounts and actor names.
pub fn list_transactions(
    conn: &Connection,
    budget_id: i64,
) -> AppResult<Vec<BudgetTransactionDto>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.budget_id, t.kind, t.amount, t.particulars, t.reference,
                t.created_by, u.username, t.created_at,
                COALESCE(t.txn_date, substr(t.created_at, 1, 10)) AS txn_date,
                t.payee, t.category
         FROM budget_transactions t
         JOIN users u ON u.id = t.created_by
         WHERE t.budget_id = ?1
         ORDER BY COALESCE(t.txn_date, substr(t.created_at, 1, 10)) DESC, t.id DESC",
    )?;
    let rows = stmt.query_map(params![budget_id], |r| {
        let kind: String = r.get(2)?;
        let amount: i64 = r.get(3)?;
        let signed_amount = if kind == "DEDUCTION" { -amount } else { amount };
        Ok(BudgetTransactionDto {
            id: r.get(0)?,
            budget_id: r.get(1)?,
            kind,
            amount,
            signed_amount,
            txn_date: r.get(9)?,
            particulars: r.get(4)?,
            payee: r.get(10)?,
            category: r.get(11)?,
            reference: r.get(5)?,
            created_by: r.get(6)?,
            created_by_name: r.get(7)?,
            created_at: r.get(8)?,
        })
    })?;
    rows.collect::<Result<_, _>>().map_err(Into::into)
}

/// Record a SUPPLEMENT or DEDUCTION atomically. A DEDUCTION that would drive the
/// balance below zero is rejected (no row written). Returns the recomputed budget.
#[allow(clippy::too_many_arguments)]
pub fn add_transaction(
    conn: &mut Connection,
    budget_id: i64,
    kind: &str,
    amount: i64,
    txn_date: Option<&str>,
    particulars: &str,
    payee: Option<&str>,
    category: Option<&str>,
    reference: Option<&str>,
    created_by: i64,
) -> AppResult<BudgetDto> {
    let kind = parse_kind(kind)?;
    validate_amount(amount)?;
    let txn_date = normalize_txn_date(txn_date)?;
    let particulars = validate_particulars(particulars)?;
    let payee = validate_payee(payee)?;
    let category = validate_category(category)?;
    let reference = validate_reference(reference)?;

    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;

    // 1. Confirm the budget exists and read its allocation + committed sums.
    let row: Option<(i64, i64, i64)> = tx
        .query_row(
            "SELECT b.initial_amount,
                    COALESCE(SUM(CASE WHEN t.kind='SUPPLEMENT' THEN t.amount END), 0),
                    COALESCE(SUM(CASE WHEN t.kind='DEDUCTION'  THEN t.amount END), 0)
             FROM budgets b
             LEFT JOIN budget_transactions t ON t.budget_id = b.id
             WHERE b.id = ?1
             GROUP BY b.id",
            params![budget_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (initial, supplemented, spent) =
        row.ok_or_else(|| AppError::ErrNotFound("budget".into()))?;
    let balance = compute_balance(initial, supplemented, spent);

    // 2. A deduction may not drive the balance negative.
    if kind == "DEDUCTION" && balance - amount < 0 {
        return Err(AppError::ErrValidation(format!(
            "This deduction of {} would exceed the available balance of {}.",
            peso(amount),
            peso(balance)
        )));
    }

    // 3. Insert the transaction and bump the budget's updated_at.
    let ts = now_iso();
    tx.execute(
        "INSERT INTO budget_transactions
            (budget_id, kind, amount, txn_date, particulars, payee, category, reference, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            budget_id, kind, amount, txn_date, particulars, payee, category, reference,
            created_by, ts
        ],
    )?;
    tx.execute(
        "UPDATE budgets SET updated_at = ?1 WHERE id = ?2",
        params![ts, budget_id],
    )?;
    tx.commit()?;

    get(conn, budget_id)
}

/// Delete a budget; its transactions cascade.
pub fn delete(conn: &Connection, id: i64) -> AppResult<()> {
    let changed = conn.execute("DELETE FROM budgets WHERE id = ?1", params![id])?;
    if changed == 0 {
        return Err(AppError::ErrNotFound("budget".into()));
    }
    Ok(())
}

/// Delete a single transaction, bump its budget's updated_at, and return the budget id.
pub fn delete_transaction(conn: &Connection, id: i64) -> AppResult<i64> {
    let budget_id: i64 = conn
        .query_row(
            "SELECT budget_id FROM budget_transactions WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::ErrNotFound("transaction".into()))?;
    conn.execute("DELETE FROM budget_transactions WHERE id = ?1", params![id])?;
    conn.execute(
        "UPDATE budgets SET updated_at = ?1 WHERE id = ?2",
        params![now_iso(), budget_id],
    )?;
    Ok(budget_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_is_initial_plus_supplements_minus_spent() {
        assert_eq!(compute_balance(10000, 5000, 3000), 12000);
        assert_eq!(compute_balance(0, 0, 0), 0);
        assert_eq!(compute_balance(1000, 0, 2000), -1000);
    }

    #[test]
    fn health_boundaries() {
        // > 25% of a positive allocation -> healthy.
        assert_eq!(classify_health(10000, 2501), "healthy");
        // exactly 25% -> low.
        assert_eq!(classify_health(10000, 2500), "low");
        // < 25% -> low.
        assert_eq!(classify_health(10000, 2499), "low");
        // zero or negative balance -> empty.
        assert_eq!(classify_health(10000, 0), "empty");
        assert_eq!(classify_health(10000, -1), "empty");
        // zero allocation with a positive balance (from supplements) -> healthy.
        assert_eq!(classify_health(0, 5000), "healthy");
    }

    #[test]
    fn amount_validation() {
        assert!(validate_amount(0).is_err());
        assert!(validate_amount(-1).is_err());
        assert!(validate_amount(1).is_ok());
        assert!(validate_amount(MAX_CENTAVOS).is_ok());
        assert!(validate_amount(MAX_CENTAVOS + 1).is_err());
    }

    #[test]
    fn kind_round_trips_and_rejects_garbage() {
        assert_eq!(parse_kind("SUPPLEMENT").unwrap(), "SUPPLEMENT");
        assert_eq!(parse_kind("DEDUCTION").unwrap(), "DEDUCTION");
        assert!(parse_kind("supplement").is_err());
        assert!(parse_kind("WITHDRAW").is_err());
    }

    #[test]
    fn peso_boundaries() {
        assert_eq!(peso(0), "₱0.00");
        assert_eq!(peso(5), "₱0.05");
        assert_eq!(peso(123456), "₱1,234.56");
        assert_eq!(peso(100000000), "₱1,000,000.00");
        assert_eq!(peso(-5000), "-₱50.00");
    }

    #[test]
    fn txn_date_normalization() {
        // Empty defaults to today's date (10-char YYYY-MM-DD).
        let today = normalize_txn_date(None).unwrap();
        assert_eq!(today.len(), 10);
        assert_eq!(today.as_bytes()[4], b'-');
        // A valid date passes through.
        assert_eq!(normalize_txn_date(Some("2026-03-15")).unwrap(), "2026-03-15");
        // Garbage is rejected.
        assert!(normalize_txn_date(Some("03/15/2026")).is_err());
        assert!(normalize_txn_date(Some("2026-3-5")).is_err());
    }

    #[test]
    fn supplement_increases_reported_balance() {
        let mut conn = crate::db::in_memory().unwrap();
        let b = create(&conn, "Travel", None, 100000, 1).unwrap();
        assert_eq!(b.balance, 100000);
        let after =
            add_transaction(&mut conn, b.id, "SUPPLEMENT", 50000, None, "grant", None, None, None, 1)
                .unwrap();
        assert_eq!(after.balance, 150000);
        assert_eq!(after.total_supplemented, 50000);
    }

    #[test]
    fn deduction_within_balance_decreases_it() {
        let mut conn = crate::db::in_memory().unwrap();
        let b = create(&conn, "Supplies", None, 100000, 1).unwrap();
        let after =
            add_transaction(&mut conn, b.id, "DEDUCTION", 40000, None, "paper", None, None, None, 1)
                .unwrap();
        assert_eq!(after.balance, 60000);
        assert_eq!(after.total_spent, 40000);
    }

    #[test]
    fn deduction_exceeding_balance_is_rejected_and_leaves_balance_unchanged() {
        let mut conn = crate::db::in_memory().unwrap();
        let b = create(&conn, "Supplies", None, 50000, 1).unwrap();
        let err = add_transaction(
            &mut conn, b.id, "DEDUCTION", 60000, None, "overspend", None, None, None, 1,
        );
        assert!(matches!(err, Err(AppError::ErrValidation(_))));
        // Balance is unchanged and no row was written.
        let reread = get(&conn, b.id).unwrap();
        assert_eq!(reread.balance, 50000);
        assert!(list_transactions(&conn, b.id).unwrap().is_empty());
    }

    #[test]
    fn zero_amount_rejected_at_add_transaction_entry() {
        let mut conn = crate::db::in_memory().unwrap();
        let b = create(&conn, "Supplies", None, 50000, 1).unwrap();
        assert!(matches!(
            add_transaction(&mut conn, b.id, "SUPPLEMENT", 0, None, "nil", None, None, None, 1),
            Err(AppError::ErrValidation(_))
        ));
    }

    #[test]
    fn delete_budget_cascades_its_transactions() {
        let mut conn = crate::db::in_memory().unwrap();
        let b = create(&conn, "Supplies", None, 50000, 1).unwrap();
        add_transaction(&mut conn, b.id, "DEDUCTION", 10000, None, "pens", None, None, None, 1)
            .unwrap();
        add_transaction(&mut conn, b.id, "SUPPLEMENT", 5000, None, "refund", None, None, None, 1)
            .unwrap();
        delete(&conn, b.id).unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM budget_transactions WHERE budget_id = ?1",
                params![b.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}
