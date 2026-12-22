//! Finance foundation (ADR 0024): chart of accounts, fiscal periods and a trial balance. Journal entries are in
//! [`journal`]. Accepted without an accounting review and with no compliance claim for any country's rules.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub mod ap;
pub mod ar;
pub mod fiscal;
pub mod fx;
pub mod journal;
pub mod payments;
pub mod reval;
pub mod statements;
pub mod stock_posting;

const TYPES: [&str; 5] = ["asset", "liability", "equity", "income", "expense"];

pub(crate) fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

// ---- Chart of accounts ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Account {
    pub id: Uuid,
    pub company_id: Uuid,
    pub code: String,
    pub name: String,
    /// asset, liability, equity, income or expense.
    pub account_type: String,
    /// False for a header account, which groups others and takes no postings.
    pub postable: bool,
    pub parent_id: Option<Uuid>,
    pub active: bool,
    /// Expense accounts only: every journal line on it needs a cost centre (ADR 0035).
    pub requires_cost_centre: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AccountInput {
    pub company_id: Uuid,
    /// 1-20 characters, unique within the company.
    pub code: String,
    /// 1-200 characters.
    pub name: String,
    /// asset, liability, equity, income or expense. Fixed once created.
    pub account_type: String,
    pub postable: bool,
    /// A header account of the same company.
    pub parent_id: Option<Uuid>,
    /// Expense accounts only. Default false.
    #[serde(default)]
    pub requires_cost_centre: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AccountPatch {
    pub name: Option<String>,
    pub active: Option<bool>,
    pub requires_cost_centre: Option<bool>,
}

macro_rules! account_cols {
    () => {
        "id, company_id, code, name, account_type, postable, parent_id, active, requires_cost_centre"
    };
}

pub async fn list_accounts(
    c: &mut PgConnection,
    company_id: Option<Uuid>,
) -> Result<Vec<Account>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        account_cols!(),
        " FROM accounts WHERE ($1::uuid IS NULL OR company_id = $1) ORDER BY company_id, code"
    ))
    .bind(company_id)
    .fetch_all(c)
    .await?)
}

pub async fn create_account(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: AccountInput,
) -> Result<Account, ApiError> {
    let (code, name) = (input.code.trim(), input.name.trim());
    if code.is_empty() || code.chars().count() > 20 {
        return Err(bad("code must be 1-20 characters"));
    }
    if name.is_empty() || name.chars().count() > 200 {
        return Err(bad("name must be 1-200 characters"));
    }
    if !TYPES.contains(&input.account_type.as_str()) {
        return Err(bad(
            "account_type must be asset, liability, equity, income or expense",
        ));
    }
    if input.requires_cost_centre && input.account_type != "expense" {
        return Err(bad("only an expense account can require a cost centre"));
    }
    if let Some(p) = input.parent_id {
        let parent: Option<(Uuid, bool)> =
            sqlx::query_as("SELECT company_id, postable FROM accounts WHERE id = $1")
                .bind(p)
                .fetch_optional(&mut *c)
                .await?;
        match parent {
            Some((co, false)) if co == input.company_id => {}
            Some((co, _)) if co != input.company_id => {
                return Err(bad("parent belongs to another company"))
            }
            Some(_) => return Err(bad("parent must be a header account")),
            None => return Err(bad("parent does not exist")),
        }
    }
    let a: Account = sqlx::query_as(concat!(
        "INSERT INTO accounts (tenant_id, company_id, code, name, account_type, postable, parent_id, requires_cost_centre)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7) RETURNING ", account_cols!(), ""
    ))
    .bind(input.company_id)
    .bind(code)
    .bind(name)
    .bind(&input.account_type)
    .bind(input.postable)
    .bind(input.parent_id)
    .bind(input.requires_cost_centre)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "account.created",
            "account",
            a.id,
            json!({ "code": a.code }),
        )
        .await?;
    Ok(a)
}

pub async fn update_account(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: AccountPatch,
) -> Result<Account, ApiError> {
    let name = patch.name.as_deref().map(str::trim);
    if name.is_some_and(|n| n.is_empty() || n.chars().count() > 200) {
        return Err(bad("name must be 1-200 characters"));
    }
    let a: Account = sqlx::query_as(concat!(
        "UPDATE accounts SET name = COALESCE($2, name), active = COALESCE($3, active), requires_cost_centre = COALESCE($4, requires_cost_centre) WHERE id = $1 RETURNING ", account_cols!(), ""
    ))
    .bind(id)
    .bind(name)
    .bind(patch.active)
    .bind(patch.requires_cost_centre)
    .fetch_optional(&mut *c)
    .await
    .map_err(|e| match e.as_database_error().and_then(|d| d.constraint()) {
        Some("accounts_cc_expense_only") => bad("only an expense account can require a cost centre"),
        _ => e.into(),
    })?
    .ok_or(ApiError::NotFound("account"))?;
    actor
        .record(
            c,
            "account.updated",
            "account",
            a.id,
            json!({ "code": a.code, "active": a.active }),
        )
        .await?;
    Ok(a)
}

/// A small generic starter chart (code, name, type, postable, parent code). Not a statutory chart for any country.
const TEMPLATE: [(&str, &str, &str, bool, Option<&str>); 13] = [
    ("1000", "Assets", "asset", false, None),
    ("1100", "Cash and bank", "asset", true, Some("1000")),
    ("1200", "Receivables", "asset", true, Some("1000")),
    ("1300", "Inventory", "asset", true, Some("1000")),
    ("2000", "Liabilities", "liability", false, None),
    ("2100", "Payables", "liability", true, Some("2000")),
    ("3000", "Equity", "equity", false, None),
    ("3100", "Owner's equity", "equity", true, Some("3000")),
    ("4000", "Income", "income", false, None),
    ("4100", "Sales", "income", true, Some("4000")),
    ("5000", "Expenses", "expense", false, None),
    ("5100", "Cost of goods", "expense", true, Some("5000")),
    ("5200", "Operating expenses", "expense", true, Some("5000")),
];

/// Adds the generic template to a company that has no accounts yet (409 otherwise). Every account stays editable.
pub async fn apply_template(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    company_id: Uuid,
) -> Result<Vec<Account>, ApiError> {
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM companies WHERE id = $1")
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
    if exists.is_none() {
        return Err(bad("company does not exist"));
    }
    let any: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM accounts WHERE company_id = $1)")
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
    if any {
        return Err(ApiError::Conflict(
            "this company already has accounts".into(),
        ));
    }
    for (code, name, ty, postable, parent) in TEMPLATE {
        let parent_id: Option<Uuid> = match parent {
            Some(p) => {
                sqlx::query_scalar("SELECT id FROM accounts WHERE company_id = $1 AND code = $2")
                    .bind(company_id)
                    .bind(p)
                    .fetch_optional(&mut *c)
                    .await?
            }
            None => None,
        };
        create_account(
            c,
            actor,
            AccountInput {
                company_id,
                code: code.into(),
                name: name.into(),
                account_type: ty.into(),
                postable,
                parent_id,
                requires_cost_centre: false,
            },
        )
        .await?;
    }
    list_accounts(c, Some(company_id)).await
}

// ---- Fiscal periods ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Period {
    pub id: Uuid,
    pub company_id: Uuid,
    pub name: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// open or closed.
    pub status: String,
    pub closed_by: Option<Uuid>,
    pub closed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PeriodInput {
    pub company_id: Uuid,
    /// 1-100 characters, unique within the company, e.g. `2026-01`.
    pub name: String,
    pub start_date: NaiveDate,
    /// On or after the start; must not overlap another period of the company.
    pub end_date: NaiveDate,
}

macro_rules! period_cols {
    () => {
        "id, company_id, name, start_date, end_date, status, closed_by, closed_at"
    };
}

pub async fn list_periods(
    c: &mut PgConnection,
    company_id: Option<Uuid>,
) -> Result<Vec<Period>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT ", period_cols!(), " FROM fiscal_periods WHERE ($1::uuid IS NULL OR company_id = $1) ORDER BY company_id, start_date"
    ))
    .bind(company_id)
    .fetch_all(c)
    .await?)
}

pub async fn create_period(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: PeriodInput,
) -> Result<Period, ApiError> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(bad("name must be 1-100 characters"));
    }
    if input.end_date < input.start_date {
        return Err(bad("end_date must not be before start_date"));
    }
    // shortcut: overlap is checked here, not by a DB exclusion constraint (needs btree_gist); upgrade if periods are ever created concurrently.
    let overlap: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal_periods WHERE company_id = $1 AND start_date <= $3 AND end_date >= $2)",
    )
    .bind(input.company_id)
    .bind(input.start_date)
    .bind(input.end_date)
    .fetch_one(&mut *c)
    .await?;
    if overlap {
        return Err(ApiError::Conflict(
            "the period overlaps another period of this company".into(),
        ));
    }
    let year =
        fiscal::year_for_new_period(c, actor, input.company_id, input.start_date, input.end_date)
            .await?;
    let p: Period = sqlx::query_as(concat!(
        "INSERT INTO fiscal_periods (tenant_id, company_id, name, start_date, end_date, fiscal_year_id)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING ", period_cols!(), ""
    ))
    .bind(input.company_id)
    .bind(name)
    .bind(input.start_date)
    .bind(input.end_date)
    .bind(year)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "fiscal_period.created",
            "fiscal_period",
            p.id,
            json!({ "name": p.name }),
        )
        .await?;
    Ok(p)
}

async fn set_period(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    close: bool,
) -> Result<Period, ApiError> {
    // FOR UPDATE queues behind any posting holding the period FOR SHARE, so close and post cannot interleave.
    let status: String =
        sqlx::query_scalar("SELECT status FROM fiscal_periods WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("fiscal period"))?;
    if (status == "closed") == close {
        return Err(ApiError::Conflict(format!(
            "the period is already {status}"
        )));
    }
    let p: Period = sqlx::query_as(concat!(
        "UPDATE fiscal_periods SET status = $2, closed_by = $3, closed_at = CASE WHEN $3::uuid IS NULL THEN NULL ELSE now() END
          WHERE id = $1 RETURNING ", period_cols!(), ""
    ))
    .bind(id)
    .bind(if close { "closed" } else { "open" })
    .bind(close.then_some(actor.user_id))
    .fetch_one(&mut *c)
    .await?;
    let action = if close {
        "fiscal_period.closed"
    } else {
        "fiscal_period.reopened"
    };
    actor
        .record(c, action, "fiscal_period", id, json!({ "name": p.name }))
        .await?;
    Ok(p)
}

/// Closes an open period: nothing more can be posted into it.
pub async fn close_period(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Period, ApiError> {
    set_period(c, actor, id, true).await
}

/// Reopens a closed period (privileged and audited).
pub async fn reopen_period(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Period, ApiError> {
    set_period(c, actor, id, false).await
}

// ---- Trial balance ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TrialBalanceParams {
    pub company_id: Uuid,
    /// First entry date included.
    pub from: NaiveDate,
    /// Last entry date included.
    pub to: NaiveDate,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TrialBalanceRow {
    pub account_id: Uuid,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub credit: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CurrencyTotal {
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub credit: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TrialBalance {
    pub rows: Vec<TrialBalanceRow>,
    /// Per currency; the two sides are equal because every posted entry balances.
    pub totals: Vec<CurrencyTotal>,
}

/// Sum of posted lines per account and currency for entries dated within `from..=to`. Opening balances are not carried in.
pub async fn trial_balance(
    c: &mut PgConnection,
    p: &TrialBalanceParams,
) -> Result<TrialBalance, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let rows: Vec<TrialBalanceRow> = sqlx::query_as(
        "SELECT a.id AS account_id, a.code, a.name, a.account_type, e.currency, sum(l.debit) AS debit, sum(l.credit) AS credit
           FROM journal_lines l
           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
           JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id
          WHERE e.company_id = $1 AND e.status = 'posted' AND e.entry_date BETWEEN $2 AND $3
          GROUP BY a.id, a.code, a.name, a.account_type, e.currency
          ORDER BY a.code, e.currency",
    )
    .bind(p.company_id)
    .bind(p.from)
    .bind(p.to)
    .fetch_all(&mut *c)
    .await?;
    let mut totals: Vec<CurrencyTotal> = Vec::new();
    for r in &rows {
        match totals.iter_mut().find(|t| t.currency == r.currency) {
            Some(t) => {
                t.debit += r.debit;
                t.credit += r.credit;
            }
            None => totals.push(CurrencyTotal {
                currency: r.currency.clone(),
                debit: r.debit,
                credit: r.credit,
            }),
        }
    }
    Ok(TrialBalance { rows, totals })
}
