//! The administrator's control tower (ADR 0059): three read-only summaries (money, operations, control) behind `audit.read`,
//! each also needing the permission of the data it shows. Every figure comes from posted data in the company's base currency.
//! Responses carry `Cache-Control: private, max-age=60`; no AI, no writes.
use crate::auth::{AppState, AuthUser, Scope};
use crate::extract::ApiQuery;
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use axum::{extract::State, http::header, response::IntoResponse, Json};
use chrono::{Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const CACHE: [(header::HeaderName, &str); 1] = [(header::CACHE_CONTROL, "private, max-age=60")];

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TowerParams {
    pub company_id: Uuid,
}

/// A figure now and the same figure 30 days earlier. `value` is null when the figure cannot be computed (see `hint`).
#[derive(Debug, Serialize, ToSchema)]
pub struct Kpi {
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub value: Option<Decimal>,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub previous: Option<Decimal>,
    /// What to do when there is no value, in words.
    pub hint: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MonthPoint {
    /// `YYYY-MM`.
    pub month: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub revenue: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub expenses: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AmountBucket {
    pub label: String,
    pub count: i64,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Ranked {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MoneySummary {
    pub currency: String,
    pub as_of: NaiveDate,
    /// The compared periods: the last 30 days against the 30 before them (balances: today against 30 days ago).
    pub period_days: i64,
    pub revenue: Kpi,
    pub expenses: Kpi,
    pub net_result: Kpi,
    pub cash: Kpi,
    pub receivables: Kpi,
    pub payables: Kpi,
    /// Twelve months ending with the current one, oldest first.
    pub months: Vec<MonthPoint>,
    pub receivables_aging: Vec<AmountBucket>,
    pub payables_aging: Vec<AmountBucket>,
    pub top_customers: Vec<Ranked>,
    pub top_suppliers: Vec<Ranked>,
}

async fn base_currency(c: &mut PgConnection, company: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT base_currency FROM companies WHERE id = $1")
        .bind(company)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| ApiError::Validation("company not found".into()))
}

/// Debits less credits of one ledger account up to two dates.
async fn balances(
    c: &mut PgConnection,
    company: Uuid,
    cur: &str,
    account: Uuid,
    d: (NaiveDate, NaiveDate),
) -> Result<(Decimal, Decimal), ApiError> {
    Ok(sqlx::query_as(
        "SELECT COALESCE(SUM(l.debit - l.credit) FILTER (WHERE e.entry_date <= $4), 0),
                COALESCE(SUM(l.debit - l.credit) FILTER (WHERE e.entry_date <= $5), 0)
           FROM journal_lines l JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
          WHERE l.account_id = $1 AND e.company_id = $2 AND e.status = 'posted' AND e.currency = $3",
    )
    .bind(account)
    .bind(company)
    .bind(cur)
    .bind(d.0)
    .bind(d.1)
    .fetch_one(&mut *c)
    .await?)
}

fn kpi(v: Option<(Decimal, Decimal)>, hint: &str) -> Kpi {
    match v {
        Some((a, b)) => Kpi {
            value: Some(a),
            previous: Some(b),
            hint: None,
        },
        None => Kpi {
            value: None,
            previous: None,
            hint: Some(hint.into()),
        },
    }
}

const BUCKETS: [&str; 4] = [
    "Not yet due",
    "1-30 days late",
    "31-60 days late",
    "Over 60 days late",
];

async fn aging(
    c: &mut PgConnection,
    sql: &'static str,
    company: Uuid,
    today: NaiveDate,
) -> Result<Vec<AmountBucket>, ApiError> {
    let rows: Vec<(i32, i64, Decimal)> = sqlx::query_as(sql)
        .bind(company)
        .bind(today)
        .fetch_all(&mut *c)
        .await?;
    Ok(BUCKETS
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let r = rows.iter().find(|r| r.0 as usize == i);
            AmountBucket {
                label: (*l).into(),
                count: r.map_or(0, |r| r.1),
                amount: r.map_or(Decimal::ZERO, |r| r.2),
            }
        })
        .collect())
}

// Open amount = total less posted allocations, in base currency by the document's frozen rate.
const AR_AGING: &str = "SELECT CASE WHEN $2 <= i.due_date THEN 0 WHEN $2 - i.due_date <= 30 THEN 1 WHEN $2 - i.due_date <= 60 THEN 2 ELSE 3 END,
        count(*), COALESCE(sum(round((i.total - pd.paid) * i.exchange_rate, 2)), 0)
   FROM customer_invoices i
   CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM receipt_allocations a JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted') pd
  WHERE i.company_id = $1 AND i.status = 'posted' AND i.total > pd.paid GROUP BY 1";
const AP_AGING: &str = "SELECT CASE WHEN $2 <= i.due_date THEN 0 WHEN $2 - i.due_date <= 30 THEN 1 WHEN $2 - i.due_date <= 60 THEN 2 ELSE 3 END,
        count(*), COALESCE(sum(round((i.total - pd.paid) * i.exchange_rate, 2)), 0)
   FROM supplier_invoices i
   CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM payment_allocations a JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
                        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted') pd
  WHERE i.company_id = $1 AND i.status = 'posted' AND i.total > pd.paid GROUP BY 1";

/// Revenue, expenses, cash, receivables and payables with their 30-day trend, twelve months of revenue and expenses, aging and the top five. Needs `audit.read` and `finance.read`.
#[utoipa::path(get, path = "/control-tower/money", operation_id = "control_tower_money", security(("bearer" = [])), params(TowerParams), responses(
    (status = 200, body = MoneySummary), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn money(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<TowerParams>,
) -> Result<impl IntoResponse, ApiError> {
    user.require("audit.read", Scope::Tenant)?;
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = &mut *tx;
    let cur = base_currency(c, p.company_id).await?;
    let today = Utc::now().date_naive();
    let (d1, d0) = (today - Duration::days(29), today - Duration::days(59)); // this and the previous 30 days
    let prev_end = d1 - Duration::days(1);

    // Flows: income and expense of the two windows.
    let flows: Vec<(String, Decimal, Decimal)> = sqlx::query_as(
        "SELECT a.account_type, COALESCE(SUM(l.debit - l.credit) FILTER (WHERE e.entry_date >= $3), 0),
                COALESCE(SUM(l.debit - l.credit) FILTER (WHERE e.entry_date < $3), 0)
           FROM journal_lines l JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
           JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id
          WHERE e.company_id = $1 AND e.status = 'posted' AND e.currency = $2 AND e.entry_date BETWEEN $4 AND $5 AND a.account_type IN ('income', 'expense')
          GROUP BY a.account_type",
    )
    .bind(p.company_id).bind(&cur).bind(d1).bind(d0).bind(today)
    .fetch_all(&mut *c)
    .await?;
    let get = |t: &str| {
        flows
            .iter()
            .find(|f| f.0 == t)
            .map_or((Decimal::ZERO, Decimal::ZERO), |f| (f.1, f.2))
    };
    let (inc, exp) = (get("income"), get("expense"));
    let (rev, exps) = ((-inc.0, -inc.1), exp);
    let net = (rev.0 - exps.0, rev.1 - exps.1);

    // Balances of the mapped accounts.
    let map: Option<(Option<Uuid>, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT bank_account_id, receivable_account_id, payable_account_id FROM finance_account_settings WHERE company_id = $1",
    )
    .bind(p.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let (bank, recv, pay) = map.unwrap_or((None, None, None));
    let mut bal = async |a: Option<Uuid>,
                         sign: Decimal|
           -> Result<Option<(Decimal, Decimal)>, ApiError> {
        Ok(match a {
            Some(a) => {
                let (x, y) = balances(&mut *c, p.company_id, &cur, a, (today, prev_end)).await?;
                Some((x * sign, y * sign))
            }
            None => None,
        })
    };
    let (cash, receivables, payables) = (
        bal(bank, Decimal::ONE).await?,
        bal(recv, Decimal::ONE).await?,
        bal(pay, -Decimal::ONE).await?,
    );

    let months: Vec<(String, Decimal, Decimal)> = sqlx::query_as(
        "WITH m AS (SELECT generate_series(date_trunc('month', $3::date) - interval '11 months', date_trunc('month', $3::date), interval '1 month')::date AS d)
         SELECT to_char(m.d, 'YYYY-MM'),
                COALESCE(-SUM(l.debit - l.credit) FILTER (WHERE a.account_type = 'income'), 0),
                COALESCE(SUM(l.debit - l.credit) FILTER (WHERE a.account_type = 'expense'), 0)
           FROM m
           LEFT JOIN journal_entries e ON e.company_id = $1 AND e.status = 'posted' AND e.currency = $2
                AND e.entry_date >= m.d AND e.entry_date < (m.d + interval '1 month')
           LEFT JOIN journal_lines l ON l.tenant_id = e.tenant_id AND l.entry_id = e.id
           LEFT JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id AND a.account_type IN ('income', 'expense')
          GROUP BY m.d ORDER BY m.d",
    )
    .bind(p.company_id).bind(&cur).bind(today)
    .fetch_all(&mut *c)
    .await?;

    let year_ago = today - Duration::days(365);
    let top_customers = sqlx::query_as(
        "SELECT cu.id, cu.name, sum(round(i.subtotal * i.exchange_rate, 2)) AS amount FROM customer_invoices i
           JOIN customers cu ON cu.tenant_id = i.tenant_id AND cu.id = i.customer_id
          WHERE i.company_id = $1 AND i.status = 'posted' AND i.invoice_date >= $2 GROUP BY cu.id, cu.name ORDER BY amount DESC, cu.name LIMIT 5",
    )
    .bind(p.company_id).bind(year_ago).fetch_all(&mut *c).await?;
    let top_suppliers = sqlx::query_as(
        "SELECT su.id, su.name, sum(round(i.subtotal * i.exchange_rate, 2)) AS amount FROM supplier_invoices i
           JOIN suppliers su ON su.tenant_id = i.tenant_id AND su.id = i.supplier_id
          WHERE i.company_id = $1 AND i.status = 'posted' AND i.invoice_date >= $2 GROUP BY su.id, su.name ORDER BY amount DESC, su.name LIMIT 5",
    )
    .bind(p.company_id).bind(year_ago).fetch_all(&mut *c).await?;

    let out = MoneySummary {
        currency: cur,
        as_of: today,
        period_days: 30,
        revenue: kpi(Some(rev), ""),
        expenses: kpi(Some(exps), ""),
        net_result: kpi(Some(net), ""),
        cash: kpi(cash, "Choose the bank account in Finance settings."),
        receivables: kpi(
            receivables,
            "Choose the receivable account in Finance settings.",
        ),
        payables: kpi(payables, "Choose the payable account in Finance settings."),
        months: months
            .into_iter()
            .map(|(month, revenue, expenses)| MonthPoint {
                month,
                revenue,
                expenses,
            })
            .collect(),
        receivables_aging: aging(&mut *c, AR_AGING, p.company_id, today).await?,
        payables_aging: aging(&mut *c, AP_AGING, p.company_id, today).await?,
        top_customers,
        top_suppliers,
    };
    Ok((CACHE, Json(out)))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StatusCount {
    pub status: String,
    pub count: i64,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub value: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CountBucket {
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WarehouseValue {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub value: Decimal,
    /// Products in stock here with no known cost, left out of `value`.
    pub uncosted: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OperationsSummary {
    pub currency: String,
    /// Draft, approved and partially received orders (open orders), with their value in base currency.
    pub purchase_orders: Vec<StatusCount>,
    pub orders_awaiting_approval: i64,
    pub requisitions_awaiting_approval: i64,
    /// Both kinds together, by how long they have waited.
    pub approval_ages: Vec<CountBucket>,
    pub oldest_approval_days: Option<i64>,
    /// Quantity in stock times the latest known cost (a stock cost, else the latest order price). Not a valuation method.
    pub stock_by_warehouse: Vec<WarehouseValue>,
}

/// Open purchase orders by status, approvals waiting with their age, and stock value by warehouse. Needs `audit.read` and `purchase_order.read`.
#[utoipa::path(get, path = "/control-tower/operations", operation_id = "control_tower_operations", security(("bearer" = [])), params(TowerParams), responses(
    (status = 200, body = OperationsSummary), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn operations(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<TowerParams>,
) -> Result<impl IntoResponse, ApiError> {
    user.require("audit.read", Scope::Tenant)?;
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = &mut *tx;
    let cur = base_currency(c, p.company_id).await?;
    let rows: Vec<(String, i64, Decimal)> = sqlx::query_as(
        "SELECT po.status, count(*), COALESCE(sum(t.total * po.exchange_rate), 0)
           FROM purchase_orders po
           LEFT JOIN (SELECT tenant_id, purchase_order_id, sum(line_total) AS total FROM purchase_order_lines GROUP BY 1, 2) t
                  ON t.tenant_id = po.tenant_id AND t.purchase_order_id = po.id
          WHERE po.company_id = $1 AND po.status IN ('draft', 'approved', 'partially_received') GROUP BY po.status",
    )
    .bind(p.company_id).fetch_all(&mut *c).await?;
    let purchase_orders = ["draft", "approved", "partially_received"]
        .iter()
        .map(|st| {
            let r = rows.iter().find(|r| r.0 == *st);
            StatusCount {
                status: (*st).into(),
                count: r.map_or(0, |r| r.1),
                value: r.map_or(Decimal::ZERO, |r| r.2),
            }
        })
        .collect();

    // Orders in draft and requisitions submitted wait for a decision; age in whole days.
    let waiting: Vec<(String, i64)> = sqlx::query_as(
        "SELECT 'po', GREATEST(0, (current_date - created_at::date))::bigint FROM purchase_orders WHERE company_id = $1 AND status = 'draft'
         UNION ALL SELECT 'req', GREATEST(0, (current_date - COALESCE(submitted_at, created_at)::date))::bigint FROM purchase_requisitions WHERE company_id = $1 AND status = 'submitted'",
    )
    .bind(p.company_id).fetch_all(&mut *c).await?;
    let edges = [
        ("Today", 0),
        ("1-3 days", 3),
        ("4-7 days", 7),
        ("Over a week", i64::MAX),
    ];
    let approval_ages = edges
        .iter()
        .enumerate()
        .map(|(i, (label, hi))| {
            let lo = if i == 0 { -1 } else { edges[i - 1].1 };
            CountBucket {
                label: (*label).into(),
                count: waiting.iter().filter(|w| w.1 > lo && w.1 <= *hi).count() as i64,
            }
        })
        .collect();

    let stock_by_warehouse: Vec<(Uuid, String, Decimal, i64)> = sqlx::query_as(
        "SELECT w.id, w.name, COALESCE(sum(b.quantity * k.cost), 0), count(*) FILTER (WHERE b.quantity > 0 AND k.cost IS NULL)
           FROM warehouses w
           LEFT JOIN stock_balances b ON b.tenant_id = w.tenant_id AND b.warehouse_id = w.id AND b.quantity > 0
           LEFT JOIN LATERAL (SELECT COALESCE(
                  (SELECT m.unit_cost FROM stock_movements m WHERE m.tenant_id = b.tenant_id AND m.product_id = b.product_id AND m.unit_cost IS NOT NULL ORDER BY m.created_at DESC LIMIT 1),
                  (SELECT l.unit_price * po.exchange_rate FROM purchase_order_lines l JOIN purchase_orders po ON po.tenant_id = l.tenant_id AND po.id = l.purchase_order_id
                    WHERE l.tenant_id = b.tenant_id AND l.product_id = b.product_id AND po.status <> 'cancelled' ORDER BY po.created_at DESC LIMIT 1)) AS cost) k ON true
          WHERE w.company_id = $1 AND w.active GROUP BY w.id, w.name ORDER BY 3 DESC, w.name",
    )
    .bind(p.company_id).fetch_all(&mut *c).await?;

    let out = OperationsSummary {
        currency: cur,
        orders_awaiting_approval: waiting.iter().filter(|w| w.0 == "po").count() as i64,
        requisitions_awaiting_approval: waiting.iter().filter(|w| w.0 == "req").count() as i64,
        oldest_approval_days: waiting.iter().map(|w| w.1).max(),
        approval_ages,
        purchase_orders,
        stock_by_warehouse: stock_by_warehouse
            .into_iter()
            .map(|(id, name, value, uncosted)| WarehouseValue {
                id,
                name,
                value,
                uncosted,
            })
            .collect(),
    };
    Ok((CACHE, Json(out)))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IntegrityStatus {
    /// Chains of this organisation: the audit log and one journal per company.
    pub chains: i64,
    /// Chains whose last verification passed.
    pub verified_ok: i64,
    /// Chains whose last verification failed.
    pub failed: i64,
    /// Chains never verified.
    pub never_verified: i64,
    /// Time of the most recent verification of any chain (UTC, ISO 8601).
    pub last_verified_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Activity {
    pub at: chrono::DateTime<Utc>,
    /// For example "Carol posted journal entry JE-2026-000112".
    pub text: String,
    /// The screen that shows the record, when there is one.
    pub link: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ControlSummary {
    pub integrity: IntegrityStatus,
    pub activity: Vec<Activity>,
}

/// "journal_entry.posted" and "JE-1" into "posted journal entry JE-1"; "stock.opening_posted" into "posted opening stock".
fn sentence(action: &str, entity: &str, meta: &serde_json::Value) -> String {
    let (head, verb) = action.split_once('.').unwrap_or((entity, "changed"));
    let what = meta
        .get("number")
        .or(meta.get("sku"))
        .or(meta.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let mut words: Vec<&str> = verb.split('_').collect();
    let v = words.pop().unwrap_or("changed");
    let subject = words
        .into_iter()
        .chain(head.split('_'))
        .collect::<Vec<_>>()
        .join(" ");
    format!("{v} {subject} {what}").trim().to_string()
}

fn link_for(entity: &str, id: Uuid) -> Option<String> {
    let base = match entity {
        "journal_entry" => "/journal-entries",
        "purchase_order" => "/purchase-orders",
        "customer_invoice" => "/customer-invoices",
        "supplier_invoice" => "/supplier-invoices",
        "sales_order" => "/sales-orders",
        _ => return None,
    };
    Some(format!("{base}/{id}"))
}

type AuditRow = (
    chrono::DateTime<Utc>,
    Option<String>,
    String,
    String,
    Uuid,
    serde_json::Value,
);

/// Ledger integrity and the latest activity in plain words. Needs `audit.read`.
#[utoipa::path(get, path = "/control-tower/control", operation_id = "control_tower_control", security(("bearer" = [])), responses(
    (status = 200, body = ControlSummary), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn control(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<impl IntoResponse, ApiError> {
    user.require("audit.read", Scope::Tenant)?;
    let chains = crate::audit_chain::status_of(&s, &user).await?;
    let ok = chains
        .iter()
        .filter(|c| c.last_verified.as_ref().is_some_and(|v| v.ok))
        .count() as i64;
    let failed = chains
        .iter()
        .filter(|c| c.last_verified.as_ref().is_some_and(|v| !v.ok))
        .count() as i64;
    let integrity = IntegrityStatus {
        chains: chains.len() as i64,
        verified_ok: ok,
        failed,
        never_verified: chains.len() as i64 - ok - failed,
        last_verified_at: chains
            .iter()
            .filter_map(|c| c.last_verified.as_ref().map(|v| v.verified_at.clone()))
            .max(),
    };
    let mut tx = s.tenant_tx(&user).await?;
    let rows: Vec<AuditRow> = sqlx::query_as(
        "SELECT a.created_at, COALESCE(u.display_name, split_part(u.email, '@', 1)), a.action, a.entity_type, a.entity_id, a.metadata
           FROM audit_logs a LEFT JOIN users u ON u.tenant_id = a.tenant_id AND u.id = a.actor_user_id
          WHERE a.action NOT LIKE 'auth.%' ORDER BY a.created_at DESC LIMIT 12",
    )
    .fetch_all(&mut *tx)
    .await?;
    let activity = rows
        .into_iter()
        .map(|(at, who, action, entity, id, meta)| {
            let who = who
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| "The system".into());
            Activity {
                at,
                text: format!("{who} {}", sentence(&action, &entity, &meta)),
                link: link_for(&entity, id),
            }
        })
        .collect();
    Ok((
        CACHE,
        Json(ControlSummary {
            integrity,
            activity,
        }),
    ))
}
