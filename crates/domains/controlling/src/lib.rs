//! Controlling foundation (ADR 0035): cost centres, an actuals report with hierarchy roll-up, and versioned budgets with a
//! variance report. Accepted without a cost-accounting review and with no compliance claim. It reads the finance tables by
//! SQL and does not depend on the finance crate.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::HashMap;
use utoipa::ToSchema;
use uuid::Uuid;

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

// ---- Cost centres ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CostCentre {
    pub id: Uuid,
    pub company_id: Uuid,
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub responsible_user_id: Option<Uuid>,
    pub active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CostCentreInput {
    pub company_id: Uuid,
    /// 1-20 characters, unique within the company. Fixed once created.
    pub code: String,
    /// 1-200 characters.
    pub name: String,
    /// A cost centre of the same company.
    pub parent_id: Option<Uuid>,
    pub responsible_user_id: Option<Uuid>,
}

/// The whole editable state (a PUT): send every field, `null` clears a parent or responsible user.
#[derive(Debug, Deserialize, ToSchema)]
pub struct CostCentreUpdate {
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub responsible_user_id: Option<Uuid>,
    pub active: bool,
}

macro_rules! cc_cols {
    () => {
        "id, company_id, code, name, parent_id, responsible_user_id, active"
    };
}

pub async fn list_cost_centres(
    c: &mut PgConnection,
    company_id: Option<Uuid>,
) -> Result<Vec<CostCentre>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        cc_cols!(),
        " FROM cost_centres WHERE ($1::uuid IS NULL OR company_id = $1) ORDER BY company_id, code"
    ))
    .bind(company_id)
    .fetch_all(c)
    .await?)
}

fn check_name(name: &str) -> Result<&str, ApiError> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 200 {
        return Err(bad("name must be 1-200 characters"));
    }
    Ok(n)
}

async fn check_parent(
    c: &mut PgConnection,
    company: Uuid,
    id: Option<Uuid>,
    parent: Option<Uuid>,
) -> Result<(), ApiError> {
    let Some(p) = parent else { return Ok(()) };
    let co: Option<Uuid> = sqlx::query_scalar("SELECT company_id FROM cost_centres WHERE id = $1")
        .bind(p)
        .fetch_optional(&mut *c)
        .await?;
    match co {
        None => return Err(bad("parent does not exist")),
        Some(co) if co != company => return Err(bad("parent belongs to another company")),
        Some(_) => {}
    }
    if let Some(id) = id {
        // Walk up from the proposed parent; meeting this cost centre means the move would close a loop.
        let cycle: bool = sqlx::query_scalar(
            "WITH RECURSIVE up(id) AS (SELECT $1::uuid UNION SELECT c.parent_id FROM cost_centres c JOIN up ON c.id = up.id WHERE c.parent_id IS NOT NULL)
             SELECT EXISTS (SELECT 1 FROM up WHERE id = $2)",
        )
        .bind(p)
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
        if cycle {
            return Err(bad("a cost centre cannot be its own ancestor"));
        }
    }
    Ok(())
}

pub async fn create_cost_centre(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: CostCentreInput,
) -> Result<CostCentre, ApiError> {
    let code = input.code.trim();
    if code.is_empty() || code.chars().count() > 20 {
        return Err(bad("code must be 1-20 characters"));
    }
    let name = check_name(&input.name)?;
    check_parent(c, input.company_id, None, input.parent_id).await?;
    let cc: CostCentre = sqlx::query_as(concat!("INSERT INTO cost_centres (tenant_id, company_id, code, name, parent_id, responsible_user_id)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING ", cc_cols!(), ""))
    .bind(input.company_id)
    .bind(code)
    .bind(name)
    .bind(input.parent_id)
    .bind(input.responsible_user_id)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "cost_centre.created",
            "cost_centre",
            cc.id,
            json!({ "code": cc.code }),
        )
        .await?;
    Ok(cc)
}

pub async fn update_cost_centre(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    u: CostCentreUpdate,
) -> Result<CostCentre, ApiError> {
    let name = check_name(&u.name)?;
    let company: Uuid =
        sqlx::query_scalar("SELECT company_id FROM cost_centres WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("cost centre"))?;
    check_parent(c, company, Some(id), u.parent_id).await?;
    let cc: CostCentre = sqlx::query_as(concat!("UPDATE cost_centres SET name = $2, parent_id = $3, responsible_user_id = $4, active = $5 WHERE id = $1 RETURNING ", cc_cols!(), ""))
    .bind(id)
    .bind(name)
    .bind(u.parent_id)
    .bind(u.responsible_user_id)
    .bind(u.active)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "cost_centre.updated",
            "cost_centre",
            id,
            json!({ "code": cc.code, "active": cc.active, "parent_id": cc.parent_id }),
        )
        .await?;
    Ok(cc)
}

// ---- Cost-centre report ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReportParams {
    pub company_id: Uuid,
    /// First entry date included.
    pub from: NaiveDate,
    /// Last entry date included.
    pub to: NaiveDate,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ReportRow {
    pub cost_centre_id: Uuid,
    pub cost_centre_code: String,
    pub account_id: Uuid,
    pub account_code: String,
    pub account_name: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub credit: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RollupRow {
    pub cost_centre_id: Uuid,
    pub code: String,
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub currency: String,
    /// Posted lines on this cost centre alone.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub own_debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub own_credit: Decimal,
    /// This cost centre plus every descendant.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rolled_debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rolled_credit: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CostCentreReport {
    /// Per cost centre, account and currency.
    pub rows: Vec<ReportRow>,
    /// Per cost centre and currency with the hierarchy roll-up. Cost centres with no postings are left out.
    pub rollup: Vec<RollupRow>,
}

/// Posted lines that carry a cost centre, dated within `from..=to`. Lines without a cost centre are not included.
pub async fn cost_centre_report(
    c: &mut PgConnection,
    p: &ReportParams,
) -> Result<CostCentreReport, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let rows: Vec<ReportRow> = sqlx::query_as(
        "SELECT cc.id AS cost_centre_id, cc.code AS cost_centre_code, a.id AS account_id, a.code AS account_code, a.name AS account_name,
                e.currency, sum(l.debit) AS debit, sum(l.credit) AS credit
           FROM journal_lines l
           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
           JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id
           JOIN cost_centres cc ON cc.tenant_id = l.tenant_id AND cc.id = l.cost_centre_id
          WHERE e.company_id = $1 AND e.status = 'posted' AND e.entry_date BETWEEN $2 AND $3
          GROUP BY cc.id, cc.code, a.id, a.code, a.name, e.currency
          ORDER BY cc.code, a.code, e.currency",
    )
    .bind(p.company_id)
    .bind(p.from)
    .bind(p.to)
    .fetch_all(&mut *c)
    .await?;
    let centres = list_cost_centres(c, Some(p.company_id)).await?;
    let parent: HashMap<Uuid, Option<Uuid>> = centres.iter().map(|x| (x.id, x.parent_id)).collect();
    // (cost centre, currency) -> (own debit, own credit, rolled debit, rolled credit)
    let mut sums: HashMap<(Uuid, String), [Decimal; 4]> = HashMap::new();
    for r in &rows {
        let own = sums
            .entry((r.cost_centre_id, r.currency.clone()))
            .or_default();
        own[0] += r.debit;
        own[1] += r.credit;
        // Add to this cost centre and every ancestor. The chain is acyclic (trigger), so the walk ends.
        let mut at = Some(r.cost_centre_id);
        while let Some(id) = at {
            let s = sums.entry((id, r.currency.clone())).or_default();
            s[2] += r.debit;
            s[3] += r.credit;
            at = parent.get(&id).copied().flatten();
        }
    }
    let mut rollup: Vec<RollupRow> = centres
        .iter()
        .flat_map(|cc| {
            sums.iter()
                .filter(move |((id, _), _)| *id == cc.id)
                .map(move |((_, cur), s)| RollupRow {
                    cost_centre_id: cc.id,
                    code: cc.code.clone(),
                    name: cc.name.clone(),
                    parent_id: cc.parent_id,
                    currency: cur.clone(),
                    own_debit: s[0],
                    own_credit: s[1],
                    rolled_debit: s[2],
                    rolled_credit: s[3],
                })
        })
        .collect();
    rollup.sort_by(|a, b| (&a.code, &a.currency).cmp(&(&b.code, &b.currency)));
    Ok(CostCentreReport { rows, rollup })
}

// ---- Budgets ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct BudgetLineInput {
    /// Any account of the company; a header account covers its descendants.
    pub account_id: Uuid,
    /// Annual amount, 0 or more, at most 4 decimal places.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12000.00")]
    pub amount: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BudgetInput {
    pub company_id: Uuid,
    pub cost_centre_id: Uuid,
    /// The calendar year in this slice.
    pub fiscal_year: i32,
    /// Three capital letters. Actuals in other currencies are not compared.
    pub currency: String,
    /// Up to 200 characters, e.g. why this version exists.
    pub note: Option<String>,
    /// At least one line, at most one per account.
    pub lines: Vec<BudgetLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BudgetHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    pub cost_centre_id: Uuid,
    pub cost_centre_code: String,
    pub fiscal_year: i32,
    pub currency: String,
    /// 1 for the first budget; every change adds the next number. The highest is current.
    pub version: i32,
    pub note: Option<String>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BudgetLine {
    pub account_id: Uuid,
    pub account_code: String,
    pub account_name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Budget {
    pub header: BudgetHeader,
    pub lines: Vec<BudgetLine>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BudgetFilter {
    pub company_id: Option<Uuid>,
    pub cost_centre_id: Option<Uuid>,
    pub fiscal_year: Option<i32>,
}

macro_rules! budget_select {
    () => {
        "SELECT b.id, b.company_id, b.cost_centre_id, cc.code AS cost_centre_code, b.fiscal_year, b.currency, b.version,
        b.note, b.created_by, b.created_at
   FROM budgets b JOIN cost_centres cc ON cc.tenant_id = b.tenant_id AND cc.id = b.cost_centre_id"
    };
}

pub async fn list_budgets(
    c: &mut PgConnection,
    f: &BudgetFilter,
) -> Result<Vec<BudgetHeader>, ApiError> {
    Ok(sqlx::query_as(concat!(budget_select!(), " WHERE ($1::uuid IS NULL OR b.company_id = $1) AND ($2::uuid IS NULL OR b.cost_centre_id = $2)
           AND ($3::int IS NULL OR b.fiscal_year = $3)
          ORDER BY b.fiscal_year DESC, cc.code, b.currency, b.version DESC"))
    .bind(f.company_id)
    .bind(f.cost_centre_id)
    .bind(f.fiscal_year)
    .fetch_all(c)
    .await?)
}

pub async fn get_budget(c: &mut PgConnection, id: Uuid) -> Result<Budget, ApiError> {
    let header: BudgetHeader = sqlx::query_as(concat!(budget_select!(), " WHERE b.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("budget"))?;
    let lines = sqlx::query_as(
        "SELECT bl.account_id, a.code AS account_code, a.name AS account_name, bl.amount
           FROM budget_lines bl JOIN accounts a ON a.tenant_id = bl.tenant_id AND a.id = bl.account_id
          WHERE bl.budget_id = $1 ORDER BY a.code",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Budget { header, lines })
}

/// Writes the next version for the company, cost centre, year and currency. Earlier versions stay as they were.
pub async fn create_budget(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: BudgetInput,
) -> Result<Budget, ApiError> {
    let currency = input.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("currency must be three capital letters"));
    }
    if !(1900..=9999).contains(&input.fiscal_year) {
        return Err(bad("fiscal_year must be 1900-9999"));
    }
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 200) {
        return Err(bad("note is at most 200 characters"));
    }
    if input.lines.is_empty() {
        return Err(bad("a budget needs at least one line"));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    for (i, l) in input.lines.iter().enumerate() {
        if l.amount.is_sign_negative() || l.amount >= limit || l.amount.normalize().scale() > 4 {
            return Err(bad(format!(
                "line {}: amount must be 0 or more, below 1000000000000, with at most 4 decimal places",
                i + 1
            )));
        }
        if input.lines[..i]
            .iter()
            .any(|o| o.account_id == l.account_id)
        {
            return Err(bad(format!(
                "line {}: the account is already on this budget",
                i + 1
            )));
        }
        let co: Option<Uuid> = sqlx::query_scalar("SELECT company_id FROM accounts WHERE id = $1")
            .bind(l.account_id)
            .fetch_optional(&mut *c)
            .await?;
        match co {
            None => return Err(bad(format!("line {}: account does not exist", i + 1))),
            Some(co) if co != input.company_id => {
                return Err(bad(format!(
                    "line {}: account belongs to another company",
                    i + 1
                )))
            }
            Some(_) => {}
        }
    }
    let cc: Option<Uuid> = sqlx::query_scalar("SELECT company_id FROM cost_centres WHERE id = $1")
        .bind(input.cost_centre_id)
        .fetch_optional(&mut *c)
        .await?;
    match cc {
        None => return Err(bad("cost centre does not exist")),
        Some(co) if co != input.company_id => {
            return Err(bad("cost centre belongs to another company"))
        }
        Some(_) => {}
    }
    // A concurrent writer for the same key trips the unique constraint (409) rather than reusing a version number.
    let version: i32 = sqlx::query_scalar(
        "SELECT COALESCE(max(version), 0) + 1 FROM budgets
          WHERE company_id = $1 AND cost_centre_id = $2 AND fiscal_year = $3 AND currency = $4",
    )
    .bind(input.company_id)
    .bind(input.cost_centre_id)
    .bind(input.fiscal_year)
    .bind(currency)
    .fetch_one(&mut *c)
    .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO budgets (tenant_id, company_id, cost_centre_id, fiscal_year, currency, version, note, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(input.company_id)
    .bind(input.cost_centre_id)
    .bind(input.fiscal_year)
    .bind(currency)
    .bind(version)
    .bind(note)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for l in &input.lines {
        sqlx::query(
            "INSERT INTO budget_lines (tenant_id, budget_id, account_id, amount)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
        )
        .bind(id)
        .bind(l.account_id)
        .bind(l.amount)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "budget.created",
            "budget",
            id,
            json!({ "cost_centre_id": input.cost_centre_id, "fiscal_year": input.fiscal_year, "version": version }),
        )
        .await?;
    get_budget(c, id).await
}

// ---- Budget vs actual ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VarianceParams {
    pub company_id: Uuid,
    pub fiscal_year: i32,
    /// Only this cost centre.
    pub cost_centre_id: Option<Uuid>,
    /// First day of the period, inside `fiscal_year`; the whole year when left out.
    pub from: Option<NaiveDate>,
    /// Last day of the period, inside `fiscal_year`; the whole year when left out.
    pub to: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VarianceRow {
    pub budget_id: Uuid,
    pub version: i32,
    pub cost_centre_id: Uuid,
    pub cost_centre_code: String,
    pub currency: String,
    pub account_id: Uuid,
    pub account_code: String,
    pub account_name: String,
    /// The annual amount.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub annual_budget: Decimal,
    /// The share of the annual amount that falls in the period: a twelfth per month, a part month by its days.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub budget: Decimal,
    /// Posted debits minus credits on the account and its descendants for the cost centre, in the budget's currency.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub actual: Decimal,
    /// Budget minus actual; negative means overspent.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub variance: Decimal,
    /// Variance as a percentage of the period budget (2 places); none when the budget is 0.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub variance_pct: Option<Decimal>,
}

/// `annual` times the months of `from..=to`, each month counting `days covered / days in month` of a twelfth.
fn prorate(annual: Decimal, year: i32, from: NaiveDate, to: NaiveDate) -> Decimal {
    let mut months = Decimal::ZERO;
    for m in 1..=12u32 {
        let first = NaiveDate::from_ymd_opt(year, m, 1).expect("month");
        let last = (if m == 12 {
            NaiveDate::from_ymd_opt(year + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(year, m + 1, 1)
        })
        .and_then(|d| d.pred_opt())
        .expect("month end");
        let (lo, hi) = (from.max(first), to.min(last));
        if hi >= lo {
            months += Decimal::from((hi - lo).num_days() + 1)
                / Decimal::from((last - first).num_days() + 1);
        }
    }
    (annual * months / Decimal::from(12))
        .round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
}

/// Current version of each budget for the year against posted actuals from 1 January to 31 December of the year.
pub async fn variance_report(
    c: &mut PgConnection,
    p: &VarianceParams,
) -> Result<Vec<VarianceRow>, ApiError> {
    if !(1900..=9999).contains(&p.fiscal_year) {
        return Err(bad("fiscal_year must be 1900-9999"));
    }
    let (year_start, year_end) = (
        NaiveDate::from_ymd_opt(p.fiscal_year, 1, 1).expect("year checked"),
        NaiveDate::from_ymd_opt(p.fiscal_year, 12, 31).expect("year checked"),
    );
    let (from, to) = (p.from.unwrap_or(year_start), p.to.unwrap_or(year_end));
    if from < year_start || to > year_end || to < from {
        return Err(bad(
            "the period must lie inside the fiscal year, the end not before the start",
        ));
    }
    let current: Vec<BudgetHeader> = sqlx::query_as(concat!(budget_select!(), " WHERE b.company_id = $1 AND b.fiscal_year = $2 AND ($3::uuid IS NULL OR b.cost_centre_id = $3)
           AND b.version = (SELECT max(o.version) FROM budgets o WHERE o.tenant_id = b.tenant_id AND o.company_id = b.company_id
                             AND o.cost_centre_id = b.cost_centre_id AND o.fiscal_year = b.fiscal_year AND o.currency = b.currency)
          ORDER BY cc.code, b.currency"))
    .bind(p.company_id)
    .bind(p.fiscal_year)
    .bind(p.cost_centre_id)
    .fetch_all(&mut *c)
    .await?;
    let mut out = Vec::new();
    for b in current {
        let rows: Vec<(Uuid, String, String, Decimal, Decimal)> = sqlx::query_as(
            "WITH RECURSIVE tree(root, id) AS (
               SELECT bl.account_id, bl.account_id FROM budget_lines bl WHERE bl.budget_id = $1
               UNION ALL
               SELECT t.root, a.id FROM tree t JOIN accounts a ON a.parent_id = t.id)
             SELECT bl.account_id, a.code, a.name, bl.amount,
                    COALESCE((SELECT sum(l.debit - l.credit)
                                FROM journal_lines l JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
                               WHERE l.account_id IN (SELECT t.id FROM tree t WHERE t.root = bl.account_id)
                                 AND l.cost_centre_id = $2 AND e.status = 'posted' AND e.currency = $3
                                 AND e.entry_date BETWEEN $4 AND $5), 0) AS actual
               FROM budget_lines bl JOIN accounts a ON a.tenant_id = bl.tenant_id AND a.id = bl.account_id
              WHERE bl.budget_id = $1 ORDER BY a.code",
        )
        .bind(b.id)
        .bind(b.cost_centre_id)
        .bind(&b.currency)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *c)
        .await?;
        for (account_id, account_code, account_name, budget, actual) in rows {
            let period_budget = prorate(budget, p.fiscal_year, from, to);
            out.push(VarianceRow {
                budget_id: b.id,
                version: b.version,
                cost_centre_id: b.cost_centre_id,
                cost_centre_code: b.cost_centre_code.clone(),
                currency: b.currency.clone(),
                account_id,
                account_code,
                account_name,
                annual_budget: budget,
                budget: period_budget,
                actual,
                variance: period_budget - actual,
                variance_pct: (!period_budget.is_zero()).then(|| {
                    ((period_budget - actual) * Decimal::from(100) / period_budget)
                        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
                }),
            });
        }
    }
    Ok(out)
}
