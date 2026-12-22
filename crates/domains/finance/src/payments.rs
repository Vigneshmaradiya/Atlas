//! Accounts payable, part 2 (ADR 0015): payments of posted invoices, the open-items and aging report and the supplier
//! statement. A payment is entered as a draft and posted by a different person; posting writes the journal entry.
use crate::ap::{r2, require_mapping};
use crate::bad;
use crate::journal::{self, EntryInput, LineInput};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Deserialize, ToSchema)]
pub struct AllocationInput {
    /// A posted invoice of the same supplier and company.
    pub invoice_id: Uuid,
    /// At most 2 decimal places; no more than the invoice still has open (a partial payment is fine).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "100.00")]
    pub amount: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PaymentInput {
    pub supplier_id: Uuid,
    pub payment_date: NaiveDate,
    /// Up to 100 characters, e.g. a bank reference.
    pub reference: Option<String>,
    /// One or more invoices, all in one currency. The payment amount is their sum.
    pub allocations: Vec<AllocationInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PaymentHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    pub number: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub payment_date: NaiveDate,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub reference: Option<String>,
    /// draft or posted.
    pub status: String,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub posted_by: Option<Uuid>,
    pub posted_at: Option<DateTime<Utc>>,
    pub journal_entry_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AllocationLine {
    pub invoice_id: Uuid,
    pub invoice_number: String,
    pub supplier_invoice_number: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Payment {
    pub header: PaymentHeader,
    pub allocations: Vec<AllocationLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PaymentPage {
    pub items: Vec<PaymentHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PaymentListParams {
    pub company_id: Option<Uuid>,
    pub supplier_id: Option<Uuid>,
    /// draft or posted.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

macro_rules! cols {
    () => {
        "SELECT p.id, p.company_id, p.number, p.supplier_id, s.name AS supplier_name, p.payment_date, p.currency,
  p.amount, p.reference, p.status, p.created_by, p.created_at, p.posted_by, p.posted_at, p.journal_entry_id
  FROM supplier_payments p JOIN suppliers s ON s.tenant_id = p.tenant_id AND s.id = p.supplier_id"
    };
}

pub async fn get_payment(c: &mut PgConnection, id: Uuid) -> Result<Payment, ApiError> {
    let header: PaymentHeader = sqlx::query_as(concat!(cols!(), " WHERE p.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("payment"))?;
    let allocations = sqlx::query_as(
        "SELECT a.invoice_id, i.number AS invoice_number, i.supplier_invoice_number, a.amount
           FROM payment_allocations a JOIN supplier_invoices i ON i.tenant_id = a.tenant_id AND i.id = a.invoice_id
          WHERE a.payment_id = $1 ORDER BY i.number",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Payment {
        header,
        allocations,
    })
}

pub async fn list_payments(
    c: &mut PgConnection,
    p: &PaymentListParams,
) -> Result<PaymentPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if p.status
        .as_deref()
        .is_some_and(|s| s != "draft" && s != "posted")
    {
        return Err(bad("unknown status"));
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM supplier_payments p WHERE ($1::uuid IS NULL OR p.company_id = $1)
           AND ($2::uuid IS NULL OR p.supplier_id = $2) AND ($3::text IS NULL OR p.status = $3)",
    )
    .bind(p.company_id)
    .bind(p.supplier_id)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        cols!(),
        " WHERE ($1::uuid IS NULL OR p.company_id = $1) AND ($2::uuid IS NULL OR p.supplier_id = $2)
            AND ($3::text IS NULL OR p.status = $3) ORDER BY p.created_at DESC, p.number DESC LIMIT $4 OFFSET $5"
    ))
    .bind(p.company_id)
    .bind(p.supplier_id)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(PaymentPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Amount still open on a posted invoice; locks the invoice row so two payments cannot both take the same balance.
async fn open_amount(
    c: &mut PgConnection,
    invoice: Uuid,
) -> Result<Option<(Uuid, Uuid, String, String, Decimal)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT i.company_id, i.supplier_id, i.currency, i.status,
                i.total - COALESCE((SELECT sum(a.amount) FROM payment_allocations a
                   JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
                  WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted'), 0)
           FROM supplier_invoices i WHERE i.id = $1 FOR UPDATE",
    )
    .bind(invoice)
    .fetch_optional(&mut *c)
    .await?)
}

/// Checks every allocation against its invoice's open balance (posted payments only count as paid).
async fn check_allocations(
    c: &mut PgConnection,
    company: Uuid,
    supplier: Uuid,
    allocs: &[(Uuid, Decimal)],
) -> Result<String, ApiError> {
    let mut currency: Option<String> = None;
    for (inv, amt) in allocs {
        let (co, su, cur, st, open) = open_amount(c, *inv)
            .await?
            .ok_or_else(|| bad("an invoice does not exist"))?;
        if co != company || su != supplier {
            return Err(bad("an invoice belongs to another supplier or company"));
        }
        if st != "posted" {
            return Err(ApiError::Conflict(format!(
                "an invoice is {st}, only posted invoices are paid"
            )));
        }
        if *amt > open {
            return Err(ApiError::Conflict(format!(
                "an allocation of {amt} exceeds the {open} still open on its invoice"
            )));
        }
        if currency.get_or_insert_with(|| cur.clone()) != &cur {
            return Err(bad("a payment covers one currency"));
        }
    }
    Ok(currency.unwrap_or_default())
}

/// Writes a draft payment of one or more posted invoices of one supplier (full or partial). Needs
/// `payment.write`; a different person posts it.
pub async fn create_payment(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: PaymentInput,
) -> Result<Payment, ApiError> {
    if input.allocations.is_empty() || input.allocations.len() > 200 {
        return Err(bad("a payment needs 1-200 allocations"));
    }
    let reference = input
        .reference
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if reference.is_some_and(|r| r.chars().count() > 100) {
        return Err(bad("reference is at most 100 characters"));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut allocs: Vec<(Uuid, Decimal)> = Vec::new();
    for (i, a) in input.allocations.iter().enumerate() {
        if a.amount <= Decimal::ZERO || a.amount >= limit || r2(a.amount) != a.amount {
            return Err(bad(format!(
                "allocation {}: amount must be above 0 with at most 2 decimal places",
                i + 1
            )));
        }
        if allocs.iter().any(|(id, _)| *id == a.invoice_id) {
            return Err(bad(format!("allocation {}: invoice listed twice", i + 1)));
        }
        allocs.push((a.invoice_id, a.amount));
    }
    // The first invoice names the company; the checks below hold the rest to it.
    let company: Uuid =
        sqlx::query_scalar("SELECT company_id FROM supplier_invoices WHERE id = $1")
            .bind(allocs[0].0)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| bad("an invoice does not exist"))?;
    let currency = check_allocations(c, company, input.supplier_id, &allocs).await?;
    let amount: Decimal = allocs.iter().map(|a| a.1).sum();
    let number = crate::fiscal::draft_number(c).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO supplier_payments (tenant_id, company_id, number, supplier_id, payment_date, currency, amount, reference, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(company)
    .bind(&number)
    .bind(input.supplier_id)
    .bind(input.payment_date)
    .bind(&currency)
    .bind(amount)
    .bind(reference)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for (inv, amt) in &allocs {
        sqlx::query(
            "INSERT INTO payment_allocations (tenant_id, payment_id, invoice_id, amount)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
        )
        .bind(id)
        .bind(inv)
        .bind(amt)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "supplier_payment.created",
            "supplier_payment",
            id,
            json!({ "number": number, "amount": amount.to_string() }),
        )
        .await?;
    get_payment(c, id).await
}

/// Posts a draft payment: re-checks the open balances under lock, then writes and posts the journal entry (debit
/// payable, credit bank) in this transaction. 409 when the poster entered it, or an account is not mapped.
pub async fn post_payment(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Payment, ApiError> {
    let row: Option<(String, Uuid, Uuid, Uuid, NaiveDate, Decimal, String)> = sqlx::query_as(
        "SELECT status, created_by, company_id, supplier_id, payment_date, amount, number FROM supplier_payments WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, created_by, company, supplier, date, amount, number) =
        row.ok_or(ApiError::NotFound("payment"))?;
    if status != "draft" {
        return Err(ApiError::Conflict("the payment is already posted".into()));
    }
    if created_by == actor.user_id {
        return Err(ApiError::Conflict(
            "the person who entered a payment cannot post it".into(),
        ));
    }
    let map = require_mapping(c, company, false).await?;
    let number = crate::fiscal::issue(
        c,
        "supplier_payments",
        id,
        company,
        "supplier_payment",
        "PAY",
        date,
        &number,
    )
    .await?;
    let mut allocs: Vec<(Uuid, Decimal)> =
        sqlx::query_as("SELECT invoice_id, amount FROM payment_allocations WHERE payment_id = $1 ORDER BY invoice_id")
            .bind(id)
            .fetch_all(&mut *c)
            .await?;
    allocs.sort_by_key(|a| a.0);
    check_allocations(c, company, supplier, &allocs).await?;
    // Booked at the invoices' frozen rates, paid at the rate of the payment date; the difference is the realised gain or loss
    // (ADR 0033). For a base-currency payment both sides are the amount and there is no extra line.
    let st = crate::fx::settlement(c, crate::fx::Side::Payment, company, date, &allocs).await?;
    let diff = crate::fx::difference_line(c, company, &st).await?;
    let mut lines = vec![
        LineInput {
            account_id: map.payable,
            debit: st.booked_total,
            credit: Decimal::ZERO,
            description: Some("accounts payable".into()),
            cost_centre_id: None,
        },
        LineInput {
            account_id: map.bank.expect("checked"),
            debit: Decimal::ZERO,
            credit: st.settled_total,
            description: Some("bank".into()),
            cost_centre_id: None,
        },
    ];
    lines.extend(diff);
    let entry = EntryInput {
        company_id: company,
        entry_date: date,
        currency: st.base_currency.clone(),
        memo: Some(format!("Supplier payment {number}")),
        lines,
    };
    let je = journal::insert_entry(c, actor, &entry, None, created_by).await?;
    journal::post(c, actor, je).await?;
    sqlx::query("UPDATE supplier_payments SET status = 'posted', posted_by = $2, posted_at = now(), journal_entry_id = $3 WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .bind(je)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "supplier_payment.posted",
            "supplier_payment",
            id,
            json!({ "number": number, "journal_entry_id": je, "currency": st.currency, "amount": amount.to_string(),
                    "settlement_rate": st.settlement_rate.to_string(), "booked_base": st.booked_total.to_string(),
                    "settled_base": st.settled_total.to_string(), "exchange_difference": st.difference.to_string() }),
        )
        .await?;
    get_payment(c, id).await
}

// ---- Open items and aging ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AgingParams {
    pub company_id: Uuid,
    /// Days past due are counted to this date; default today.
    pub as_of: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OpenItem {
    pub invoice_id: Uuid,
    pub number: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub supplier_invoice_number: String,
    pub due_date: NaiveDate,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub open: Decimal,
    /// Positive when overdue, 0 or negative when not yet due.
    pub days_overdue: i64,
    /// current (not overdue), 1-30, 31-60 or 61+.
    pub bucket: String,
}

#[derive(Debug, Serialize, ToSchema, Default)]
pub struct AgingRow {
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub current: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub days_1_30: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub days_31_60: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub days_61_plus: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AgingReport {
    pub as_of: NaiveDate,
    /// Posted invoices with something still open, by due date.
    pub items: Vec<OpenItem>,
    /// One row per supplier and currency.
    pub rows: Vec<AgingRow>,
}

pub fn bucket(days_overdue: i64) -> &'static str {
    match days_overdue {
        ..=0 => "current",
        1..=30 => "1-30",
        31..=60 => "31-60",
        _ => "61+",
    }
}

pub async fn aging(c: &mut PgConnection, p: &AgingParams) -> Result<AgingReport, ApiError> {
    let as_of = p.as_of.unwrap_or_else(|| Utc::now().date_naive());
    let h: Vec<crate::ap::InvoiceHeader> = sqlx::query_as(concat!(
        crate::ap::select!(),
        " WHERE i.company_id = $1 AND i.status = 'posted' AND i.total > pd.paid ORDER BY s.name, i.due_date, i.number"
    ))
    .bind(p.company_id)
    .fetch_all(&mut *c)
    .await?;
    let mut items = Vec::new();
    let mut rows: Vec<AgingRow> = Vec::new();
    for i in h {
        let days = (as_of - i.due_date).num_days();
        let b = bucket(days);
        let idx = match rows
            .iter()
            .position(|r| r.supplier_id == i.supplier_id && r.currency == i.currency)
        {
            Some(x) => x,
            None => {
                rows.push(AgingRow {
                    supplier_id: i.supplier_id,
                    supplier_name: i.supplier_name.clone(),
                    currency: i.currency.clone(),
                    ..Default::default()
                });
                rows.len() - 1
            }
        };
        let r = &mut rows[idx];
        match b {
            "current" => r.current += i.open,
            "1-30" => r.days_1_30 += i.open,
            "31-60" => r.days_31_60 += i.open,
            _ => r.days_61_plus += i.open,
        }
        r.total += i.open;
        items.push(OpenItem {
            invoice_id: i.id,
            number: i.number,
            supplier_id: i.supplier_id,
            supplier_name: i.supplier_name,
            supplier_invoice_number: i.supplier_invoice_number,
            due_date: i.due_date,
            currency: i.currency,
            open: i.open,
            days_overdue: days,
            bucket: b.into(),
        });
    }
    Ok(AgingReport { as_of, items, rows })
}

// ---- Supplier statement ----

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct StatementParams {
    pub company_id: Uuid,
    /// One currency per statement.
    pub currency: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StatementRow {
    pub date: NaiveDate,
    /// invoice, cancellation or payment.
    pub kind: String,
    pub document_id: Uuid,
    pub number: String,
    /// The supplier's invoice number or the payment reference.
    pub reference: Option<String>,
    /// Added to what is owed (invoices) or taken off it (negative: payments and cancellations).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
    /// Owed to the supplier after this line.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub balance: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Statement {
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub currency: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Owed before `from`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub opening_balance: Decimal,
    pub lines: Vec<StatementRow>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub closing_balance: Decimal,
}

/// Posted invoices add to the balance owed, cancellations and posted payments reduce it.
pub async fn statement(
    c: &mut PgConnection,
    supplier_id: Uuid,
    p: &StatementParams,
) -> Result<Statement, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let name: String = sqlx::query_scalar("SELECT name FROM suppliers WHERE id = $1")
        .bind(supplier_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("supplier"))?;
    let rows: Vec<(NaiveDate, String, Uuid, String, Option<String>, Decimal)> = sqlx::query_as(
        "SELECT * FROM (
           SELECT invoice_date AS d, 'invoice' AS kind, id, number, supplier_invoice_number AS reference, total AS amount
             FROM supplier_invoices WHERE status IN ('posted', 'cancelled')
              AND company_id = $1 AND supplier_id = $2 AND currency = $3
           UNION ALL
           SELECT cancelled_at::date, 'cancellation', id, number, supplier_invoice_number, -total
             FROM supplier_invoices WHERE status = 'cancelled' AND company_id = $1 AND supplier_id = $2 AND currency = $3
           UNION ALL
           SELECT payment_date, 'payment', id, number, reference, -amount
             FROM supplier_payments WHERE status = 'posted' AND company_id = $1 AND supplier_id = $2 AND currency = $3
         ) x ORDER BY d, kind, number",
    )
    .bind(p.company_id)
    .bind(supplier_id)
    .bind(&p.currency)
    .fetch_all(&mut *c)
    .await?;
    let opening: Decimal = rows.iter().filter(|r| r.0 < p.from).map(|r| r.5).sum();
    let mut balance = opening;
    let mut lines = Vec::new();
    for r in rows.into_iter().filter(|r| r.0 >= p.from && r.0 <= p.to) {
        balance += r.5;
        lines.push(StatementRow {
            date: r.0,
            kind: r.1,
            document_id: r.2,
            number: r.3,
            reference: r.4,
            amount: r.5,
            balance,
        });
    }
    Ok(Statement {
        supplier_id,
        supplier_name: name,
        currency: p.currency.clone(),
        from: p.from,
        to: p.to,
        opening_balance: opening,
        lines,
        closing_balance: balance,
    })
}
