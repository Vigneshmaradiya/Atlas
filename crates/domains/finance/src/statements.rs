//! Financial statements (ADR 0059): profit and loss, balance sheet and account lines, all from posted journal lines in the
//! company's base currency. No accounting review and no compliance claim for any country's rules.
use crate::bad;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// A figure and, when a comparison period was asked for, the same figure for that period.
#[derive(Debug, Clone, Copy, Serialize, ToSchema, PartialEq)]
pub struct Figure {
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub compare: Option<Decimal>,
}

/// One account of a statement, in its natural sign (income, liabilities and equity as credits, expenses and assets as debits).
/// Header accounts are included so the screen can nest children under them; their own amount is zero.
#[derive(Debug, Serialize, ToSchema)]
pub struct StatementAccount {
    pub account_id: Uuid,
    pub code: String,
    pub name: String,
    /// asset, liability, equity, income or expense.
    pub account_type: String,
    pub parent_id: Option<Uuid>,
    pub postable: bool,
    pub figure: Figure,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ProfitLossParams {
    pub company_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Comparison period; give both dates or neither.
    pub compare_from: Option<NaiveDate>,
    pub compare_to: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProfitLoss {
    /// The company's base currency; every amount is in it.
    pub currency: String,
    pub generated_at: DateTime<Utc>,
    /// Posted entries in another currency than the base, left out of every figure (ADR 0057 has no translation yet).
    pub excluded_entries: i64,
    pub accounts: Vec<StatementAccount>,
    pub revenue: Figure,
    pub expenses: Figure,
    /// Revenue less expenses.
    pub net_result: Figure,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BalanceSheetParams {
    pub company_id: Uuid,
    /// Every posted entry dated on or before this day is included.
    pub as_of: NaiveDate,
    pub compare_as_of: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BalanceSheet {
    pub currency: String,
    pub generated_at: DateTime<Utc>,
    pub excluded_entries: i64,
    /// Asset, liability and equity accounts.
    pub accounts: Vec<StatementAccount>,
    pub assets: Figure,
    pub liabilities: Figure,
    /// Equity accounts plus the result.
    pub equity: Figure,
    /// Income less expenses of every posted entry up to the date. Atlas has no year-end close yet, so it is not split by year.
    pub result_to_date: Figure,
    /// Assets less (liabilities plus equity); zero when the books balance.
    pub difference: Figure,
}

#[derive(Debug, sqlx::FromRow)]
struct Raw {
    account_id: Uuid,
    code: String,
    name: String,
    account_type: String,
    parent_id: Option<Uuid>,
    postable: bool,
    /// Debits less credits.
    cur: Decimal,
    cmp: Decimal,
}

async fn base_currency(c: &mut PgConnection, company: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT base_currency FROM companies WHERE id = $1")
        .bind(company)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| bad("company not found"))
}

/// Debits less credits per account for posted base-currency entries: `cur` over `from..=to`, `cmp` over the comparison range.
/// A `None` start is open (balance sheet: from the beginning); `cmp` of `None` leaves `cmp` at zero.
async fn raw(
    c: &mut PgConnection,
    company: Uuid,
    currency: &str,
    cur: (Option<NaiveDate>, NaiveDate),
    cmp: Option<(Option<NaiveDate>, NaiveDate)>,
    types: &[&str],
) -> Result<Vec<Raw>, ApiError> {
    let (cf, ct) = cmp.map_or((None, None), |(f, t)| (f, Some(t)));
    Ok(sqlx::query_as(
        "SELECT a.id AS account_id, a.code, a.name, a.account_type, a.parent_id, a.postable,
                COALESCE(SUM(l.debit - l.credit) FILTER (WHERE e.entry_date <= $4 AND ($3::date IS NULL OR e.entry_date >= $3)), 0) AS cur,
                COALESCE(SUM(l.debit - l.credit) FILTER (WHERE $6::date IS NOT NULL AND e.entry_date <= $6 AND ($5::date IS NULL OR e.entry_date >= $5)), 0) AS cmp
           FROM accounts a
           LEFT JOIN journal_lines l ON l.tenant_id = a.tenant_id AND l.account_id = a.id
           LEFT JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
                AND e.status = 'posted' AND e.company_id = a.company_id AND e.currency = $2
          WHERE a.company_id = $1 AND a.account_type = ANY($7)
          GROUP BY a.id
          ORDER BY a.code",
    )
    .bind(company)
    .bind(currency)
    .bind(cur.0)
    .bind(cur.1)
    .bind(cf)
    .bind(ct)
    .bind(types.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    .fetch_all(&mut *c)
    .await?)
}

async fn excluded(
    c: &mut PgConnection,
    company: Uuid,
    currency: &str,
    from: Option<NaiveDate>,
    to: NaiveDate,
) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM journal_entries WHERE company_id = $1 AND status = 'posted' AND currency <> $2
            AND entry_date <= $4 AND ($3::date IS NULL OR entry_date >= $3)",
    )
    .bind(company)
    .bind(currency)
    .bind(from)
    .bind(to)
    .fetch_one(&mut *c)
    .await?)
}

/// `sign` is 1 for debit-natural accounts and -1 for credit-natural ones.
fn sign(account_type: &str) -> Decimal {
    if matches!(account_type, "asset" | "expense") {
        Decimal::ONE
    } else {
        -Decimal::ONE
    }
}

fn accounts(rows: &[Raw], has_cmp: bool) -> Vec<StatementAccount> {
    rows.iter()
        .map(|r| {
            let s = sign(&r.account_type);
            StatementAccount {
                account_id: r.account_id,
                code: r.code.clone(),
                name: r.name.clone(),
                account_type: r.account_type.clone(),
                parent_id: r.parent_id,
                postable: r.postable,
                figure: Figure {
                    amount: r.cur * s,
                    compare: has_cmp.then_some(r.cmp * s),
                },
            }
        })
        .collect()
}

/// Sum of the natural-sign amounts of one account type.
fn total(list: &[StatementAccount], ty: &str, has_cmp: bool) -> Figure {
    let it = list.iter().filter(|a| a.account_type == ty);
    Figure {
        amount: it.clone().map(|a| a.figure.amount).sum(),
        compare: has_cmp.then(|| it.map(|a| a.figure.compare.unwrap_or_default()).sum()),
    }
}

fn minus(a: Figure, b: Figure) -> Figure {
    Figure {
        amount: a.amount - b.amount,
        compare: a.compare.zip(b.compare).map(|(x, y)| x - y),
    }
}

fn plus(a: Figure, b: Figure) -> Figure {
    Figure {
        amount: a.amount + b.amount,
        compare: a.compare.zip(b.compare).map(|(x, y)| x + y),
    }
}

/// Both comparison dates or neither; the end not before the start.
fn compare_range(
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Option<(Option<NaiveDate>, NaiveDate)>, ApiError> {
    match (from, to) {
        (None, None) => Ok(None),
        (Some(f), Some(t)) if t >= f => Ok(Some((Some(f), t))),
        _ => Err(bad(
            "give both comparison dates, the end not before the start",
        )),
    }
}

/// Income and expense accounts for a period and an optional comparison period.
pub async fn profit_loss(
    c: &mut PgConnection,
    p: &ProfitLossParams,
) -> Result<ProfitLoss, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let cmp = compare_range(p.compare_from, p.compare_to)?;
    let currency = base_currency(c, p.company_id).await?;
    let rows = raw(
        c,
        p.company_id,
        &currency,
        (Some(p.from), p.to),
        cmp,
        &["income", "expense"],
    )
    .await?;
    let accounts = accounts(&rows, cmp.is_some());
    let (revenue, expenses) = (
        total(&accounts, "income", cmp.is_some()),
        total(&accounts, "expense", cmp.is_some()),
    );
    Ok(ProfitLoss {
        excluded_entries: excluded(c, p.company_id, &currency, Some(p.from), p.to).await?,
        currency,
        generated_at: Utc::now(),
        accounts,
        net_result: minus(revenue, expenses),
        revenue,
        expenses,
    })
}

/// Balances of every posted entry up to the date, with the result so far added to equity so the sheet balances.
pub async fn balance_sheet(
    c: &mut PgConnection,
    p: &BalanceSheetParams,
) -> Result<BalanceSheet, ApiError> {
    let currency = base_currency(c, p.company_id).await?;
    let cmp = p.compare_as_of.map(|d| (None, d));
    let rows = raw(
        c,
        p.company_id,
        &currency,
        (None, p.as_of),
        cmp,
        &["asset", "liability", "equity", "income", "expense"],
    )
    .await?;
    let has = cmp.is_some();
    let all = accounts(&rows, has);
    let result_to_date = minus(total(&all, "income", has), total(&all, "expense", has));
    let assets = total(&all, "asset", has);
    let liabilities = total(&all, "liability", has);
    let equity = plus(total(&all, "equity", has), result_to_date);
    let difference = minus(assets, plus(liabilities, equity));
    Ok(BalanceSheet {
        excluded_entries: excluded(c, p.company_id, &currency, None, p.as_of).await?,
        currency,
        generated_at: Utc::now(),
        accounts: all
            .into_iter()
            .filter(|a| matches!(a.account_type.as_str(), "asset" | "liability" | "equity"))
            .collect(),
        assets,
        liabilities,
        equity,
        result_to_date,
        difference,
    })
}

// ---- Cash flow (indirect method) ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CashFlowParams {
    pub company_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Comparison period; give both dates or neither.
    pub compare_from: Option<NaiveDate>,
    pub compare_to: Option<NaiveDate>,
}

/// Indirect cash flow statement (ADR 0061). Every account figure is its effect on cash: a rise in an asset (not cash) or a fall
/// in a liability or equity account is negative.
#[derive(Debug, Serialize, ToSchema)]
pub struct CashFlow {
    pub currency: String,
    pub generated_at: DateTime<Utc>,
    pub excluded_entries: i64,
    /// Code and name of the cash account chosen in Finance settings (its sub-accounts count as cash too).
    pub cash_account: String,
    /// Non-cash asset, liability and equity accounts with their effect on cash for the period.
    pub accounts: Vec<StatementAccount>,
    /// Profit and loss net result of the period.
    pub net_result: Figure,
    /// Effect of the change in other assets (receivables, stock, ...).
    pub assets: Figure,
    /// Effect of the change in liabilities (payables, tax, ...).
    pub liabilities: Figure,
    /// Net result plus the effects of assets and liabilities.
    pub operating: Figure,
    /// Effect of the change in equity accounts (capital, drawings). There is no investing section: the chart has no asset classes.
    pub financing: Figure,
    /// Operating plus financing.
    pub net_movement: Figure,
    pub opening_cash: Figure,
    pub closing_cash: Figure,
    /// Opening cash plus net movement less closing cash; zero when the books balance.
    pub difference: Figure,
}

fn scale(f: Figure, k: Decimal) -> Figure {
    Figure {
        amount: f.amount * k,
        compare: f.compare.map(|v| v * k),
    }
}

/// Sum of `cur` and `cmp` over the rows in `ids`.
fn sum_of(rows: &[Raw], ids: &std::collections::HashSet<Uuid>, has_cmp: bool) -> Figure {
    let it = rows.iter().filter(|r| ids.contains(&r.account_id));
    Figure {
        amount: it.clone().map(|r| r.cur).sum(),
        compare: has_cmp.then(|| it.map(|r| r.cmp).sum()),
    }
}

/// Cash flow of a period from posted entries: net result, then the cash effect of every other balance-sheet movement, ending at
/// the closing cash read independently from the ledger (the check line).
pub async fn cash_flow(c: &mut PgConnection, p: &CashFlowParams) -> Result<CashFlow, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let cmp = compare_range(p.compare_from, p.compare_to)?;
    let has = cmp.is_some();
    let currency = base_currency(c, p.company_id).await?;
    let cash_id: Option<Uuid> = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT bank_account_id FROM finance_account_settings WHERE company_id = $1",
    )
    .bind(p.company_id)
    .fetch_optional(&mut *c)
    .await?
    .flatten();
    let cash_id = cash_id.ok_or_else(|| {
        bad("choose the bank account in Finance settings first: it is the cash of this statement")
    })?;
    let all = ["asset", "liability", "equity", "income", "expense"];
    let day_before = |d: NaiveDate| d.pred_opt().unwrap_or(d);
    let period = raw(c, p.company_id, &currency, (Some(p.from), p.to), cmp, &all).await?;
    let opening = raw(
        c,
        p.company_id,
        &currency,
        (None, day_before(p.from)),
        cmp.and_then(|(f, _)| f).map(|f| (None, day_before(f))),
        &all,
    )
    .await?;
    let closing = raw(
        c,
        p.company_id,
        &currency,
        (None, p.to),
        cmp.map(|(_, t)| (None, t)),
        &all,
    )
    .await?;
    // The cash account and everything below it.
    let mut cash = std::collections::HashSet::from([cash_id]);
    while let Some(r) = period
        .iter()
        .find(|r| !cash.contains(&r.account_id) && r.parent_id.is_some_and(|x| cash.contains(&x)))
    {
        cash.insert(r.account_id);
    }
    let cash_account = period
        .iter()
        .find(|r| r.account_id == cash_id)
        .map(|r| format!("{} {}", r.code, r.name))
        .ok_or_else(|| {
            bad("the bank account chosen in Finance settings is not an asset account")
        })?;
    let natural = accounts(&period, has);
    let net_result = minus(
        total(&natural, "income", has),
        total(&natural, "expense", has),
    );
    // Cash effect of an account = minus its debit-less-credit movement: assets are shown debit-natural, the rest credit-natural.
    let list: Vec<StatementAccount> = natural
        .into_iter()
        .filter(|a| {
            matches!(a.account_type.as_str(), "asset" | "liability" | "equity")
                && !cash.contains(&a.account_id)
        })
        .map(|mut a| {
            a.figure = scale(
                a.figure,
                if a.account_type == "asset" {
                    -Decimal::ONE
                } else {
                    Decimal::ONE
                },
            );
            a
        })
        .collect();
    let (assets, liabilities, financing) = (
        total(&list, "asset", has),
        total(&list, "liability", has),
        total(&list, "equity", has),
    );
    let operating = plus(plus(net_result, assets), liabilities);
    let net_movement = plus(operating, financing);
    let (opening_cash, closing_cash) = (sum_of(&opening, &cash, has), sum_of(&closing, &cash, has));
    let difference = minus(plus(opening_cash, net_movement), closing_cash);
    Ok(CashFlow {
        excluded_entries: excluded(c, p.company_id, &currency, Some(p.from), p.to).await?,
        currency,
        generated_at: Utc::now(),
        cash_account,
        accounts: list,
        net_result,
        assets,
        liabilities,
        operating,
        financing,
        net_movement,
        opening_cash,
        closing_cash,
        difference,
    })
}

// ---- Account lines (general ledger view) ----

const LINE_LIMIT: i64 = 2000;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AccountLinesParams {
    pub company_id: Uuid,
    pub account_id: Uuid,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Only lines booked on this cost centre (the drill-down of Budget vs actual).
    pub cost_centre_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AccountLine {
    pub entry_id: Uuid,
    pub entry_number: String,
    pub entry_date: NaiveDate,
    pub line_no: i32,
    pub description: Option<String>,
    pub memo: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub credit: Decimal,
    /// Debits less credits from the beginning, including this line.
    #[sqlx(skip)]
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub balance: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountLines {
    pub currency: String,
    pub account_code: String,
    pub account_name: String,
    pub account_type: String,
    /// Debits less credits of everything posted before `from`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub opening: Decimal,
    pub lines: Vec<AccountLine>,
    /// True when more than 2000 lines matched and the later ones are not shown.
    pub truncated: bool,
}

/// Posted base-currency lines of one account in a date range, oldest first, with a running balance.
pub async fn account_lines(
    c: &mut PgConnection,
    p: &AccountLinesParams,
) -> Result<AccountLines, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let currency = base_currency(c, p.company_id).await?;
    let (account_code, account_name, account_type): (String, String, String) = sqlx::query_as(
        "SELECT code, name, account_type FROM accounts WHERE id = $1 AND company_id = $2",
    )
    .bind(p.account_id)
    .bind(p.company_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| bad("account not found"))?;
    let opening: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(l.debit - l.credit), 0) FROM journal_lines l
           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
          WHERE l.account_id IN (WITH RECURSIVE t(id) AS (SELECT $1::uuid UNION ALL SELECT a.id FROM accounts a JOIN t ON a.parent_id = t.id) SELECT id FROM t) AND e.company_id = $2 AND e.status = 'posted' AND e.currency = $3 AND e.entry_date < $4
            AND ($5::uuid IS NULL OR l.cost_centre_id = $5)",
    )
    .bind(p.account_id)
    .bind(p.company_id)
    .bind(&currency)
    .bind(p.from)
    .bind(p.cost_centre_id)
    .fetch_one(&mut *c)
    .await?;
    let mut lines: Vec<AccountLine> = sqlx::query_as(
        "SELECT e.id AS entry_id, e.number AS entry_number, e.entry_date, l.line_no, l.description, e.memo, l.debit, l.credit
           FROM journal_lines l
           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
          WHERE l.account_id IN (WITH RECURSIVE t(id) AS (SELECT $1::uuid UNION ALL SELECT a.id FROM accounts a JOIN t ON a.parent_id = t.id) SELECT id FROM t) AND e.company_id = $2 AND e.status = 'posted' AND e.currency = $3 AND e.entry_date BETWEEN $4 AND $5
            AND ($7::uuid IS NULL OR l.cost_centre_id = $7)
          ORDER BY e.entry_date, e.number, l.line_no
          LIMIT $6",
    )
    .bind(p.account_id)
    .bind(p.company_id)
    .bind(&currency)
    .bind(p.from)
    .bind(p.to)
    .bind(LINE_LIMIT + 1)
    .bind(p.cost_centre_id)
    .fetch_all(&mut *c)
    .await?;
    let truncated = lines.len() as i64 > LINE_LIMIT;
    lines.truncate(LINE_LIMIT as usize);
    let mut run = opening;
    for l in &mut lines {
        run += l.debit - l.credit;
        l.balance = run;
    }
    Ok(AccountLines {
        currency,
        account_code,
        account_name,
        account_type,
        opening,
        lines,
        truncated,
    })
}
