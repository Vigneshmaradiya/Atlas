//! Accounts receivable (ADR 0038): customer invoices created from a sales order's deliveries, posting to the ledger, void by
//! reversal, customer receipts, the aging report and the customer statement. Atlas makes no compliance claim for any
//! country's accounting or tax rules. Tax is computed by `atlas_tax` (ADR 0043): coded tax is booked per code, an old ad-hoc
//! per-line rate stays inside revenue.
//!
//! Finance never reads sales logic (ADR 0020). The caller passes what the order and its non-reversed deliveries say as
//! [`SoFacts`]; the API layer builds it from the sales crate. Finance only stores foreign keys to those documents.
use crate::ap::{get_account_settings, r2};
use crate::bad;
use crate::journal::{self, EntryInput, LineInput, ReverseInput};
use crate::payments::{bucket, AgingParams, StatementParams};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Days, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

// ---- Facts from sales ----

/// One delivered line: a (non-reversed) delivery of an order line.
#[derive(Debug, Clone)]
pub struct SoFact {
    pub delivery_id: Uuid,
    pub delivery_number: String,
    pub sales_order_line_id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub delivered: Decimal,
    pub unit_price: Decimal,
    /// The order line's tax selection (ADR 0043); an invoice line starts from it.
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
}

/// What the order and its deliveries say, passed in by the API layer.
#[derive(Debug, Clone)]
pub struct SoFacts {
    pub sales_order_id: Uuid,
    pub company_id: Uuid,
    pub customer_id: Uuid,
    pub currency: String,
    pub lines: Vec<SoFact>,
}

// ---- Billing roll-up and links ----

#[derive(Debug, Serialize, ToSchema)]
pub struct BillingLine {
    pub delivery_id: Uuid,
    pub delivery_number: String,
    pub sales_order_line_id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub delivered: Decimal,
    /// On draft and posted invoices (void ones release their quantity).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub invoiced: Decimal,
    /// Delivered and not yet invoiced.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub remaining: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct InvoiceRef {
    pub id: Uuid,
    pub number: String,
    /// draft, posted or void.
    pub status: String,
    pub invoice_date: NaiveDate,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// The deliveries its lines bill.
    pub delivery_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderBilling {
    pub sales_order_id: Uuid,
    /// nothing_delivered, not_invoiced, partly_invoiced or invoiced (all that was delivered is on an invoice).
    pub status: String,
    pub lines: Vec<BillingLine>,
    pub invoices: Vec<InvoiceRef>,
}

async fn invoiced_by_line(
    c: &mut PgConnection,
    order: Uuid,
    posted_only: bool,
    exclude: Option<Uuid>,
) -> Result<Vec<(Uuid, Uuid, Decimal)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT l.delivery_id, l.sales_order_line_id, sum(l.quantity)
           FROM customer_invoice_lines l JOIN customer_invoices i ON i.tenant_id = l.tenant_id AND i.id = l.invoice_id
          WHERE i.sales_order_id = $1 AND ($3::uuid IS NULL OR i.id <> $3)
            AND (i.status = 'posted' OR (NOT $2 AND i.status = 'draft'))
          GROUP BY l.delivery_id, l.sales_order_line_id",
    )
    .bind(order)
    .bind(posted_only)
    .bind(exclude)
    .fetch_all(&mut *c)
    .await?)
}

fn taken(v: &[(Uuid, Uuid, Decimal)], d: Uuid, l: Uuid) -> Decimal {
    v.iter()
        .find(|x| x.0 == d && x.1 == l)
        .map(|x| x.2)
        .unwrap_or(Decimal::ZERO)
}

/// Delivered, invoiced and still-to-invoice quantities per delivery line, the order's invoices and an overall status.
pub async fn billing(c: &mut PgConnection, facts: &SoFacts) -> Result<OrderBilling, ApiError> {
    let inv = invoiced_by_line(c, facts.sales_order_id, false, None).await?;
    let lines: Vec<BillingLine> = facts
        .lines
        .iter()
        .map(|f| {
            let invoiced = taken(&inv, f.delivery_id, f.sales_order_line_id);
            BillingLine {
                delivery_id: f.delivery_id,
                delivery_number: f.delivery_number.clone(),
                sales_order_line_id: f.sales_order_line_id,
                line_no: f.line_no,
                product_id: f.product_id,
                sku: f.sku.clone(),
                product_name: f.product_name.clone(),
                delivered: f.delivered,
                invoiced,
                remaining: (f.delivered - invoiced).max(Decimal::ZERO),
                unit_price: f.unit_price,
            }
        })
        .collect();
    let delivered: Decimal = lines.iter().map(|l| l.delivered).sum();
    let invoiced: Decimal = lines.iter().map(|l| l.invoiced).sum();
    let remaining: Decimal = lines.iter().map(|l| l.remaining).sum();
    let status = if delivered.is_zero() {
        "nothing_delivered"
    } else if invoiced.is_zero() {
        "not_invoiced"
    } else if remaining.is_zero() {
        "invoiced"
    } else {
        "partly_invoiced"
    };
    let invoices = sqlx::query_as(
        "SELECT i.id, i.number, i.status, i.invoice_date, i.currency, i.total,
                ARRAY(SELECT DISTINCT l.delivery_id FROM customer_invoice_lines l
                       WHERE l.tenant_id = i.tenant_id AND l.invoice_id = i.id) AS delivery_ids
           FROM customer_invoices i WHERE i.sales_order_id = $1 ORDER BY i.created_at, i.number",
    )
    .bind(facts.sales_order_id)
    .fetch_all(&mut *c)
    .await?;
    Ok(OrderBilling {
        sales_order_id: facts.sales_order_id,
        status: status.into(),
        lines,
        invoices,
    })
}

// ---- Invoices ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct CustomerInvoiceLineInput {
    /// The delivery this line bills.
    pub delivery_id: Uuid,
    /// The order line delivered by it.
    pub sales_order_line_id: Uuid,
    /// At most 4 decimal places; no more than was delivered and not yet invoiced.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "5")]
    pub quantity: Decimal,
    /// Optional tax rate in percent (0-100, at most 2 decimal places), stored as given. Default 0.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "10")]
    pub tax_rate: Option<Decimal>,
    /// An output tax code instead of `tax_rate`. Default: the order line's code or group.
    pub tax_code_id: Option<Uuid>,
    /// An output tax group instead of a code.
    pub tax_group_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CustomerInvoiceInput {
    pub sales_order_id: Uuid,
    pub invoice_date: NaiveDate,
    /// On or after the invoice date; default the invoice date plus the customer's payment terms.
    pub due_date: Option<NaiveDate>,
    /// 1 invoice-currency unit in base-currency units (ADR 0057). Default: the rate of the order. Only a draft can change it.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    pub lines: Vec<CustomerInvoiceLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerInvoiceHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    /// Internal number, per company.
    pub number: String,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub sales_order_id: Uuid,
    pub sales_order_number: String,
    pub invoice_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency: String,
    /// The company's base currency, the invoice's frozen rate to it and the total in it (ADR 0057).
    pub base_currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub exchange_rate: Decimal,
    /// draft, posted or void.
    pub status: String,
    /// For a posted invoice: unpaid, partially_paid or paid, from posted receipts. Empty otherwise.
    pub payment_status: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// `total * exchange_rate`, rounded to the base currency's minor units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_total: Decimal,
    /// Sum of posted receipts allocated to this invoice.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub paid: Decimal,
    /// Still to collect: total minus paid for a posted invoice, otherwise 0.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub open: Decimal,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub posted_by: Option<Uuid>,
    pub posted_at: Option<DateTime<Utc>>,
    pub journal_entry_id: Option<Uuid>,
    pub voided_by: Option<Uuid>,
    pub voided_at: Option<DateTime<Utc>>,
    /// The reversing journal entry written when the invoice was voided.
    pub void_entry_id: Option<Uuid>,
    /// Number of the credit note issued by the void (ADR 0056); empty until then.
    pub credit_note_number: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerInvoiceLine {
    pub line_no: i32,
    pub delivery_id: Uuid,
    pub delivery_number: String,
    pub sales_order_line_id: Uuid,
    pub order_line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    /// The ad-hoc rate in percent, as entered (0 when a tax code or group was used).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_rate: Decimal,
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
    /// The price contains the tax: the line total is gross.
    pub tax_inclusive: bool,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub line_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_amount: Decimal,
}

/// A receipt that is allocated to an invoice (a successor document).
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerReceiptRef {
    pub id: Uuid,
    pub number: String,
    /// draft or posted.
    pub status: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomerInvoice {
    pub header: CustomerInvoiceHeader,
    pub lines: Vec<CustomerInvoiceLine>,
    /// What each line was taxed with, per code (the snapshot taken when the invoice was entered).
    pub taxes: Vec<atlas_tax::LineTaxRow>,
    /// Receipts applied to this invoice, drafts included.
    pub receipts: Vec<CustomerReceiptRef>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomerInvoicePage {
    pub items: Vec<CustomerInvoiceHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CustomerInvoiceListParams {
    pub company_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    pub sales_order_id: Option<Uuid>,
    /// draft, posted or void.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

macro_rules! select {
    () => {
        "SELECT i.id, i.company_id, i.number, i.customer_id, cu.name AS customer_name, i.sales_order_id,
        so.number AS sales_order_number, i.invoice_date, i.due_date, i.currency, co.base_currency, i.exchange_rate, i.status,
        CASE WHEN i.status <> 'posted' THEN NULL WHEN pd.paid >= i.total THEN 'paid'
             WHEN pd.paid > 0 THEN 'partially_paid' ELSE 'unpaid' END AS payment_status,
        i.subtotal, i.tax_total, i.total, round(i.total * i.exchange_rate, bc.minor_units) AS base_total, pd.paid,
        CASE WHEN i.status = 'posted' THEN i.total - pd.paid ELSE 0 END AS open,
        i.created_by, i.created_at, i.posted_by, i.posted_at, i.journal_entry_id, i.voided_by, i.voided_at, i.void_entry_id, i.credit_note_number
   FROM customer_invoices i
   JOIN customers cu ON cu.tenant_id = i.tenant_id AND cu.id = i.customer_id
   JOIN sales_orders so ON so.tenant_id = i.tenant_id AND so.id = i.sales_order_id
   JOIN companies co ON co.tenant_id = i.tenant_id AND co.id = i.company_id
   JOIN currencies bc ON bc.code = co.base_currency
   CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM receipt_allocations a
        JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted') pd"
    };
}

/// Serialises every invoicing action on one order, so two requests cannot both take the same delivered quantity.
async fn lock_order(c: &mut PgConnection, order: Uuid) -> Result<(), ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 42))")
        .bind(order.to_string())
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Writes a draft invoice for part or all of what was delivered and not yet invoiced. The price is the order line's.
/// Entering needs `customer_invoice.write`; a different person posts it.
pub async fn create_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: CustomerInvoiceInput,
    facts: &SoFacts,
) -> Result<CustomerInvoice, ApiError> {
    if input.sales_order_id != facts.sales_order_id {
        return Err(bad("the facts are for another sales order"));
    }
    if input.lines.is_empty() || input.lines.len() > 200 {
        return Err(bad("an invoice needs 1-200 lines"));
    }
    lock_order(c, facts.sales_order_id).await?;
    let inv = invoiced_by_line(c, facts.sales_order_id, false, None).await?;
    let limit = Decimal::from(1_000_000_000_000_i64);
    // (fact, ad-hoc rate, line total)
    let mut rows = Vec::new();
    for (i, l) in input.lines.iter().enumerate() {
        let n = i + 1;
        if l.quantity <= Decimal::ZERO || l.quantity >= limit {
            return Err(bad(format!("line {n}: quantity must be greater than 0")));
        }
        if l.quantity.normalize().scale() > 4 {
            return Err(bad(format!("line {n}: at most 4 decimal places")));
        }
        let rate = l.tax_rate.unwrap_or(Decimal::ZERO);
        if rate.is_sign_negative() || rate > Decimal::from(100) || rate.normalize().scale() > 2 {
            return Err(bad(format!(
                "line {n}: tax rate is 0-100 percent with at most 2 decimal places"
            )));
        }
        if input.lines[..i].iter().any(|o| {
            o.delivery_id == l.delivery_id && o.sales_order_line_id == l.sales_order_line_id
        }) {
            return Err(bad(format!("line {n}: delivery line is listed twice")));
        }
        let f = facts
            .lines
            .iter()
            .find(|f| {
                f.delivery_id == l.delivery_id && f.sales_order_line_id == l.sales_order_line_id
            })
            .ok_or_else(|| {
                bad(format!(
                    "line {n}: that delivery line does not exist or was reversed"
                ))
            })?;
        let left = f.delivered - taken(&inv, f.delivery_id, f.sales_order_line_id);
        if l.quantity > left {
            return Err(ApiError::Conflict(format!(
                "line {n}: {} exceeds the {} delivered and not yet invoiced",
                l.quantity,
                left.max(Decimal::ZERO)
            )));
        }
        rows.push((f, rate, r2(l.quantity * f.unit_price)));
    }
    // Tax per line in Rust (ADR 0043). A line's own rate is ad-hoc; else its code or group; else the order line's.
    let ins: Vec<atlas_tax::LineIn> = rows
        .iter()
        .zip(&input.lines)
        .map(|((f, _, total), l)| {
            let own = l.tax_code_id.is_some() || l.tax_group_id.is_some() || l.tax_rate.is_some();
            atlas_tax::LineIn {
                product_id: f.product_id,
                amount: *total,
                sel: atlas_tax::Selection {
                    tax_code_id: if own { l.tax_code_id } else { f.tax_code_id },
                    tax_group_id: if own { l.tax_group_id } else { f.tax_group_id },
                    tax_rate: l.tax_rate,
                },
            }
        })
        .collect();
    let taxes = atlas_tax::compute_lines(
        c,
        atlas_tax::Side::Output,
        facts.customer_id,
        input.invoice_date,
        &ins,
        true,
    )
    .await?;
    // An inclusive line's total is gross: its net is the total less its tax.
    let subtotal: Decimal = rows
        .iter()
        .zip(&taxes)
        .map(|(r, t)| if t.inclusive { r.2 - t.tax } else { r.2 })
        .sum();
    let tax: Decimal = taxes.iter().map(|t| t.tax).sum();
    if subtotal + tax <= Decimal::ZERO {
        return Err(bad("the invoice total must be greater than 0"));
    }
    let terms: i32 = sqlx::query_scalar("SELECT payment_terms_days FROM customers WHERE id = $1")
        .bind(facts.customer_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(|| bad("customer does not exist"))?;
    let due = input.due_date.unwrap_or_else(|| {
        input
            .invoice_date
            .checked_add_days(Days::new(terms as u64))
            .unwrap_or(input.invoice_date)
    });
    if due < input.invoice_date {
        return Err(bad("due date must not be before the invoice date"));
    }
    let order_rate: Decimal =
        sqlx::query_scalar("SELECT exchange_rate FROM sales_orders WHERE id = $1")
            .bind(facts.sales_order_id)
            .fetch_one(&mut *c)
            .await?;
    let rate = crate::fx::invoice_rate(
        c,
        facts.company_id,
        &facts.currency,
        order_rate,
        input.exchange_rate,
    )
    .await?;
    let number = crate::fiscal::draft_number(c).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO customer_invoices (tenant_id, company_id, number, customer_id, sales_order_id, invoice_date, due_date,
           currency, subtotal, tax_total, total, created_by, exchange_rate)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
         RETURNING id",
    )
    .bind(facts.company_id)
    .bind(&number)
    .bind(facts.customer_id)
    .bind(facts.sales_order_id)
    .bind(input.invoice_date)
    .bind(due)
    .bind(&facts.currency)
    .bind(subtotal)
    .bind(tax)
    .bind(subtotal + tax)
    .bind(actor.user_id)
    .bind(rate)
    .fetch_one(&mut *c)
    .await?;
    for (i, (f, rate, _)) in rows.iter().enumerate() {
        let t = &taxes[i];
        sqlx::query(
            "INSERT INTO customer_invoice_lines (tenant_id, invoice_id, line_no, delivery_id, sales_order_line_id, product_id,
               quantity, unit_price, tax_rate, tax_amount, tax_code_id, tax_group_id, tax_inclusive)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(f.delivery_id)
        .bind(f.sales_order_line_id)
        .bind(f.product_id)
        .bind(input.lines[i].quantity)
        .bind(f.unit_price)
        .bind(rate)
        .bind(t.tax)
        .bind(t.tax_code_id)
        .bind(t.tax_group_id)
        .bind(t.inclusive)
        .execute(&mut *c)
        .await?;
        atlas_tax::write_parts(
            c,
            atlas_tax::Doc::CustomerInvoice,
            id,
            i as i32 + 1,
            &t.parts,
        )
        .await?;
    }
    actor
        .record(
            c,
            "customer_invoice.created",
            "customer_invoice",
            id,
            json!({ "number": number, "sales_order_id": facts.sales_order_id, "total": (subtotal + tax).to_string() }),
        )
        .await?;
    get_invoice(c, id).await
}

pub async fn get_invoice(c: &mut PgConnection, id: Uuid) -> Result<CustomerInvoice, ApiError> {
    let header: CustomerInvoiceHeader = sqlx::query_as(concat!(select!(), " WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("customer invoice"))?;
    let lines = sqlx::query_as(
        "SELECT l.line_no, l.delivery_id, d.number AS delivery_number, l.sales_order_line_id, sl.line_no AS order_line_no,
                l.product_id, p.sku, p.name AS product_name, l.quantity, l.unit_price, l.tax_rate, l.tax_code_id, l.tax_group_id, l.tax_inclusive, l.line_total, l.tax_amount
           FROM customer_invoice_lines l
           JOIN deliveries d ON d.tenant_id = l.tenant_id AND d.id = l.delivery_id
           JOIN sales_order_lines sl ON sl.tenant_id = l.tenant_id AND sl.id = l.sales_order_line_id
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
          WHERE l.invoice_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let receipts = sqlx::query_as(
        "SELECT r.id, r.number, r.status, a.amount FROM receipt_allocations a
           JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
          WHERE a.invoice_id = $1 ORDER BY r.number",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let taxes = atlas_tax::line_taxes(c, atlas_tax::Doc::CustomerInvoice, id).await?;
    Ok(CustomerInvoice {
        header,
        lines,
        taxes,
        receipts,
    })
}

pub async fn list_invoices(
    c: &mut PgConnection,
    p: &CustomerInvoiceListParams,
) -> Result<CustomerInvoicePage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if p.status
        .as_deref()
        .is_some_and(|s| !["draft", "posted", "void"].contains(&s))
    {
        return Err(bad("unknown status"));
    }
    let filter = "($1::uuid IS NULL OR i.company_id = $1) AND ($2::uuid IS NULL OR i.customer_id = $2)
            AND ($3::text IS NULL OR i.status = $3) AND ($4::uuid IS NULL OR i.sales_order_id = $4)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM customer_invoices i WHERE {filter}"
    )))
    .bind(p.company_id)
    .bind(p.customer_id)
    .bind(&p.status)
    .bind(p.sales_order_id)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE {filter} ORDER BY i.created_at DESC, i.number DESC LIMIT $5 OFFSET $6",
        select!()
    )))
    .bind(p.company_id)
    .bind(p.customer_id)
    .bind(&p.status)
    .bind(p.sales_order_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(CustomerInvoicePage {
        items,
        total,
        limit,
        offset,
    })
}

// ---- Posting and voiding ----

struct Mapping {
    receivable: Uuid,
    revenue: Uuid,
    bank: Uuid,
}

/// Refuses (409) unless the accounts a posting needs are mapped for the company.
async fn require_mapping(
    c: &mut PgConnection,
    company: Uuid,
    invoice: bool,
) -> Result<Mapping, ApiError> {
    let s = get_account_settings(c, company).await?;
    let missing = |what: &str| {
        ApiError::Conflict(format!(
            "set the {what} in the finance account settings first"
        ))
    };
    let receivable = s
        .receivable_account_id
        .ok_or_else(|| missing("receivable account"))?;
    let (revenue, bank) = if invoice {
        (
            s.revenue_account_id
                .ok_or_else(|| missing("revenue account"))?,
            Uuid::nil(),
        )
    } else {
        (
            Uuid::nil(),
            s.bank_account_id.ok_or_else(|| missing("bank account"))?,
        )
    };
    Ok(Mapping {
        receivable,
        revenue,
        bank,
    })
}

/// Posts a draft invoice: re-checks the lines against what is still delivered (a delivery reversed since entry blocks
/// it), then writes and posts the journal entry (debit receivable, credit revenue, both for the total) in this
/// transaction. The entry is created in the name of the person who entered the invoice so a different person posts it.
pub async fn post_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    facts: &SoFacts,
) -> Result<CustomerInvoice, ApiError> {
    lock_order(c, facts.sales_order_id).await?;
    let inv = get_invoice(c, id).await?;
    let h = &inv.header;
    if h.sales_order_id != facts.sales_order_id {
        return Err(bad("the facts are for another sales order"));
    }
    if h.status != "draft" {
        return Err(ApiError::Conflict(format!(
            "the invoice is already {}",
            h.status
        )));
    }
    if h.created_by == actor.user_id {
        return Err(ApiError::Conflict(
            "the person who entered an invoice cannot post it".into(),
        ));
    }
    let map = require_mapping(c, h.company_id, true).await?;
    let others = invoiced_by_line(c, h.sales_order_id, true, Some(id)).await?;
    for l in &inv.lines {
        let delivered = facts
            .lines
            .iter()
            .find(|f| {
                f.delivery_id == l.delivery_id && f.sales_order_line_id == l.sales_order_line_id
            })
            .map(|f| f.delivered)
            .unwrap_or(Decimal::ZERO);
        if taken(&others, l.delivery_id, l.sales_order_line_id) + l.quantity > delivered {
            return Err(ApiError::Conflict(format!(
                "line {}: more is invoiced than is delivered (was a delivery reversed?)",
                l.line_no
            )));
        }
    }
    // The legal number is taken here, at issue, inside this transaction (ADR 0056); it needs an open fiscal year.
    let number = crate::fiscal::issue(
        c,
        "customer_invoices",
        id,
        h.company_id,
        "customer_invoice",
        "CI",
        h.invoice_date,
        &h.number,
    )
    .await?;
    // Revenue is the net; coded tax goes to its tax payable account, one line per code (ADR 0043). An ad-hoc rate has no
    // account and stays in revenue, as before.
    let tax_lines =
        atlas_tax::postings(c, atlas_tax::Doc::CustomerInvoice, id, h.company_id).await?;
    let coded: Decimal = tax_lines.iter().map(|t| t.amount).sum();
    let mut lines = vec![LineInput {
        account_id: map.receivable,
        debit: h.total,
        credit: Decimal::ZERO,
        description: Some(format!("customer invoice {number}")),
        cost_centre_id: None,
    }];
    // The revenue line always exists here (index 1); it carries the rounding remainder when the invoice is converted to the
    // base currency, and an empty one is dropped.
    lines.push(LineInput {
        account_id: map.revenue,
        debit: Decimal::ZERO,
        credit: (h.total - coded).max(Decimal::ZERO),
        description: Some("revenue".into()),
        cost_centre_id: None,
    });
    for t in &tax_lines {
        lines.push(LineInput {
            account_id: t.account_id,
            debit: Decimal::ZERO,
            credit: t.amount,
            description: Some(format!("output tax {}", t.code)),
            cost_centre_id: None,
        });
    }
    // Posted in the company base currency from the invoice's frozen rate (ADR 0057).
    let base = atlas_currency::base_currency(c, h.company_id).await?;
    atlas_currency::check_postable_rate(&h.currency, &base, h.exchange_rate)?;
    let (currency, lines) = crate::fx::to_base_entry(
        c,
        h.company_id,
        &h.currency,
        lines.into_iter().map(|l| (l, h.exchange_rate)).collect(),
        1,
    )
    .await?;
    let entry = EntryInput {
        company_id: h.company_id,
        entry_date: h.invoice_date,
        currency,
        memo: Some(format!("Customer invoice {number}")),
        lines,
    };
    let je = journal::insert_entry(c, actor, &entry, None, h.created_by).await?;
    journal::post(c, actor, je).await?;
    sqlx::query(
        "UPDATE customer_invoices SET status = 'posted', posted_by = $2, posted_at = now(), journal_entry_id = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(je)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "customer_invoice.posted",
            "customer_invoice",
            id,
            json!({ "number": number, "journal_entry_id": je, "total": h.total.to_string() }),
        )
        .await?;
    get_invoice(c, id).await
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct VoidInput {
    /// Date of the reversing entry; default today. It posts into the open period covering this date.
    pub entry_date: Option<NaiveDate>,
}

/// Voids a posted invoice by reversal: a linked reversing entry is written and posted and the invoice marked void.
/// Refused (409) once a posted receipt is allocated to it, and when the voider posted it (the reversal is created in
/// the poster's name, a different person posts it).
pub async fn void_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: VoidInput,
) -> Result<CustomerInvoice, ApiError> {
    let row: Option<(String, Option<Uuid>, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT status, posted_by, journal_entry_id, sales_order_id FROM customer_invoices WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (_, _, _, order) = row.ok_or(ApiError::NotFound("customer invoice"))?;
    lock_order(c, order).await?;
    let row: Option<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT status, posted_by, journal_entry_id FROM customer_invoices WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, posted_by, je) = row.ok_or(ApiError::NotFound("customer invoice"))?;
    let (Some(posted_by), Some(je), "posted") = (posted_by, je, status.as_str()) else {
        return Err(ApiError::Conflict(
            "only a posted invoice can be voided".into(),
        ));
    };
    if posted_by == actor.user_id {
        return Err(ApiError::Conflict(
            "the person who posted an invoice cannot void it".into(),
        ));
    }
    let paid: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM receipt_allocations a JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
          WHERE a.invoice_id = $1 AND r.status = 'posted')",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if paid {
        return Err(ApiError::Conflict(
            "the invoice has receipts; it cannot be voided".into(),
        ));
    }
    let rev = journal::reverse_as(
        c,
        actor,
        posted_by,
        je,
        ReverseInput {
            entry_date: input.entry_date,
        },
    )
    .await?;
    journal::post(c, actor, rev.header.id).await?;
    // The void is the credit note: it takes the next credit note number of the year of the reversing entry (ADR 0056).
    let (year, _) =
        crate::fiscal::open_year(c, rev.header.company_id, rev.header.entry_date).await?;
    let credit_note =
        crate::fiscal::allocate(c, rev.header.company_id, "credit_note", "CN", year).await?;
    sqlx::query(
        "UPDATE customer_invoices SET status = 'void', voided_by = $2, voided_at = now(), void_entry_id = $3, credit_note_number = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(rev.header.id)
    .bind(&credit_note)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "customer_invoice.voided",
            "customer_invoice",
            id,
            json!({ "reversal_entry_id": rev.header.id, "credit_note_number": credit_note }),
        )
        .await?;
    get_invoice(c, id).await
}

// ---- Receipts ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReceiptAllocationInput {
    /// A posted invoice of the same customer and company.
    pub invoice_id: Uuid,
    /// At most 2 decimal places; no more than the invoice still has open (a partial receipt is fine).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "100.00")]
    pub amount: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CustomerReceiptInput {
    pub customer_id: Uuid,
    pub receipt_date: NaiveDate,
    /// Up to 100 characters, e.g. a bank reference.
    pub reference: Option<String>,
    /// One or more invoices, all in one currency. The receipt amount is their sum; there is no unapplied cash.
    pub allocations: Vec<ReceiptAllocationInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomerReceiptHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    pub number: String,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub receipt_date: NaiveDate,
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
pub struct ReceiptAllocationLine {
    pub invoice_id: Uuid,
    pub invoice_number: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomerReceipt {
    pub header: CustomerReceiptHeader,
    pub allocations: Vec<ReceiptAllocationLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomerReceiptPage {
    pub items: Vec<CustomerReceiptHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReceiptListParams {
    pub company_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    /// draft or posted.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

macro_rules! rcols {
    () => {
        "SELECT r.id, r.company_id, r.number, r.customer_id, cu.name AS customer_name, r.receipt_date, r.currency,
  r.amount, r.reference, r.status, r.created_by, r.created_at, r.posted_by, r.posted_at, r.journal_entry_id
  FROM customer_receipts r JOIN customers cu ON cu.tenant_id = r.tenant_id AND cu.id = r.customer_id"
    };
}

pub async fn get_receipt(c: &mut PgConnection, id: Uuid) -> Result<CustomerReceipt, ApiError> {
    let header: CustomerReceiptHeader = sqlx::query_as(concat!(rcols!(), " WHERE r.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("receipt"))?;
    let allocations = sqlx::query_as(
        "SELECT a.invoice_id, i.number AS invoice_number, a.amount
           FROM receipt_allocations a JOIN customer_invoices i ON i.tenant_id = a.tenant_id AND i.id = a.invoice_id
          WHERE a.receipt_id = $1 ORDER BY i.number",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(CustomerReceipt {
        header,
        allocations,
    })
}

pub async fn list_receipts(
    c: &mut PgConnection,
    p: &ReceiptListParams,
) -> Result<CustomerReceiptPage, ApiError> {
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
        "SELECT count(*) FROM customer_receipts r WHERE ($1::uuid IS NULL OR r.company_id = $1)
           AND ($2::uuid IS NULL OR r.customer_id = $2) AND ($3::text IS NULL OR r.status = $3)",
    )
    .bind(p.company_id)
    .bind(p.customer_id)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        rcols!(),
        " WHERE ($1::uuid IS NULL OR r.company_id = $1) AND ($2::uuid IS NULL OR r.customer_id = $2)
            AND ($3::text IS NULL OR r.status = $3) ORDER BY r.created_at DESC, r.number DESC LIMIT $4 OFFSET $5"
    ))
    .bind(p.company_id)
    .bind(p.customer_id)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(CustomerReceiptPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Open amount of a posted invoice; locks the invoice row so two receipts cannot both take the same balance.
async fn open_amount(
    c: &mut PgConnection,
    invoice: Uuid,
) -> Result<Option<(Uuid, Uuid, String, String, Decimal)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT i.company_id, i.customer_id, i.currency, i.status,
                i.total - COALESCE((SELECT sum(a.amount) FROM receipt_allocations a
                   JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                  WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted'), 0)
           FROM customer_invoices i WHERE i.id = $1 FOR UPDATE",
    )
    .bind(invoice)
    .fetch_optional(&mut *c)
    .await?)
}

/// Checks every allocation against its invoice's open balance (only posted receipts count as collected).
async fn check_allocations(
    c: &mut PgConnection,
    company: Uuid,
    customer: Uuid,
    allocs: &[(Uuid, Decimal)],
) -> Result<String, ApiError> {
    let mut currency: Option<String> = None;
    for (inv, amt) in allocs {
        let (co, cu, cur, st, open) = open_amount(c, *inv)
            .await?
            .ok_or_else(|| bad("an invoice does not exist"))?;
        if co != company || cu != customer {
            return Err(bad("an invoice belongs to another customer or company"));
        }
        if st != "posted" {
            return Err(ApiError::Conflict(format!(
                "an invoice is {st}, only posted invoices are collected"
            )));
        }
        if *amt > open {
            return Err(ApiError::Conflict(format!(
                "an allocation of {amt} exceeds the {open} still open on its invoice"
            )));
        }
        if currency.get_or_insert_with(|| cur.clone()) != &cur {
            return Err(bad("a receipt covers one currency"));
        }
    }
    Ok(currency.unwrap_or_default())
}

/// Writes a draft receipt applied to one or more posted invoices of one customer (full or partial). Needs
/// `receipt.write`; a different person posts it. Applying more than an invoice has open is refused (409).
pub async fn create_receipt(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: CustomerReceiptInput,
) -> Result<CustomerReceipt, ApiError> {
    if input.allocations.is_empty() || input.allocations.len() > 200 {
        return Err(bad("a receipt needs 1-200 allocations"));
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
    let company: Uuid =
        sqlx::query_scalar("SELECT company_id FROM customer_invoices WHERE id = $1")
            .bind(allocs[0].0)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| bad("an invoice does not exist"))?;
    let currency = check_allocations(c, company, input.customer_id, &allocs).await?;
    let amount: Decimal = allocs.iter().map(|a| a.1).sum();
    let number = crate::fiscal::draft_number(c).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO customer_receipts (tenant_id, company_id, number, customer_id, receipt_date, currency, amount, reference, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(company)
    .bind(&number)
    .bind(input.customer_id)
    .bind(input.receipt_date)
    .bind(&currency)
    .bind(amount)
    .bind(reference)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for (inv, amt) in &allocs {
        sqlx::query(
            "INSERT INTO receipt_allocations (tenant_id, receipt_id, invoice_id, amount)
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
            "customer_receipt.created",
            "customer_receipt",
            id,
            json!({ "number": number, "amount": amount.to_string() }),
        )
        .await?;
    get_receipt(c, id).await
}

/// Posts a draft receipt: re-checks the open balances under lock, then writes and posts the journal entry (debit
/// bank, credit receivable) in this transaction. 409 when the poster entered it, or an account is not mapped.
pub async fn post_receipt(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<CustomerReceipt, ApiError> {
    let row: Option<(String, Uuid, Uuid, Uuid, NaiveDate, Decimal, String)> = sqlx::query_as(
        "SELECT status, created_by, company_id, customer_id, receipt_date, amount, number FROM customer_receipts WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, created_by, company, customer, date, amount, number) =
        row.ok_or(ApiError::NotFound("receipt"))?;
    if status != "draft" {
        return Err(ApiError::Conflict("the receipt is already posted".into()));
    }
    if created_by == actor.user_id {
        return Err(ApiError::Conflict(
            "the person who entered a receipt cannot post it".into(),
        ));
    }
    let map = require_mapping(c, company, false).await?;
    let number = crate::fiscal::issue(
        c,
        "customer_receipts",
        id,
        company,
        "customer_receipt",
        "RC",
        date,
        &number,
    )
    .await?;
    let mut allocs: Vec<(Uuid, Decimal)> = sqlx::query_as(
        "SELECT invoice_id, amount FROM receipt_allocations WHERE receipt_id = $1 ORDER BY invoice_id",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    allocs.sort_by_key(|a| a.0);
    check_allocations(c, company, customer, &allocs).await?;
    // Booked at the invoices' frozen rates, received at the rate of the receipt date (ADR 0062).
    let st = crate::fx::settlement(c, crate::fx::Side::Receipt, company, date, &allocs).await?;
    let diff = crate::fx::difference_line(c, company, &st).await?;
    let mut lines = vec![
        LineInput {
            account_id: map.bank,
            debit: st.settled_total,
            credit: Decimal::ZERO,
            description: Some("bank".into()),
            cost_centre_id: None,
        },
        LineInput {
            account_id: map.receivable,
            debit: Decimal::ZERO,
            credit: st.booked_total,
            description: Some("accounts receivable".into()),
            cost_centre_id: None,
        },
    ];
    lines.extend(diff);
    let entry = EntryInput {
        company_id: company,
        entry_date: date,
        currency: st.base_currency.clone(),
        memo: Some(format!("Customer receipt {number}")),
        lines,
    };
    let je = journal::insert_entry(c, actor, &entry, None, created_by).await?;
    journal::post(c, actor, je).await?;
    sqlx::query("UPDATE customer_receipts SET status = 'posted', posted_by = $2, posted_at = now(), journal_entry_id = $3 WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .bind(je)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "customer_receipt.posted",
            "customer_receipt",
            id,
            json!({ "number": number, "journal_entry_id": je, "currency": st.currency, "amount": amount.to_string(),
                    "settlement_rate": st.settlement_rate.to_string(), "booked_base": st.booked_total.to_string(),
                    "settled_base": st.settled_total.to_string(), "exchange_difference": st.difference.to_string() }),
        )
        .await?;
    get_receipt(c, id).await
}

// ---- Aging ----

#[derive(Debug, Serialize, ToSchema)]
pub struct ArOpenItem {
    pub invoice_id: Uuid,
    pub number: String,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub sales_order_number: String,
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
pub struct ArAgingRow {
    pub customer_id: Uuid,
    pub customer_name: String,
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
pub struct ArAgingReport {
    pub as_of: NaiveDate,
    /// Posted invoices with something still open, by due date.
    pub items: Vec<ArOpenItem>,
    /// One row per customer and currency.
    pub rows: Vec<ArAgingRow>,
}

pub async fn aging(c: &mut PgConnection, p: &AgingParams) -> Result<ArAgingReport, ApiError> {
    let as_of = p.as_of.unwrap_or_else(|| Utc::now().date_naive());
    let h: Vec<CustomerInvoiceHeader> = sqlx::query_as(concat!(
        select!(),
        " WHERE i.company_id = $1 AND i.status = 'posted' AND i.total > pd.paid ORDER BY cu.name, i.due_date, i.number"
    ))
    .bind(p.company_id)
    .fetch_all(&mut *c)
    .await?;
    let mut items = Vec::new();
    let mut rows: Vec<ArAgingRow> = Vec::new();
    for i in h {
        let days = (as_of - i.due_date).num_days();
        let b = bucket(days);
        let idx = match rows
            .iter()
            .position(|r| r.customer_id == i.customer_id && r.currency == i.currency)
        {
            Some(x) => x,
            None => {
                rows.push(ArAgingRow {
                    customer_id: i.customer_id,
                    customer_name: i.customer_name.clone(),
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
        items.push(ArOpenItem {
            invoice_id: i.id,
            number: i.number,
            customer_id: i.customer_id,
            customer_name: i.customer_name,
            sales_order_number: i.sales_order_number,
            due_date: i.due_date,
            currency: i.currency,
            open: i.open,
            days_overdue: days,
            bucket: b.into(),
        });
    }
    Ok(ArAgingReport { as_of, items, rows })
}

// ---- Customer statement ----

#[derive(Debug, Serialize, ToSchema)]
pub struct ArStatementRow {
    pub date: NaiveDate,
    /// invoice, void or receipt.
    pub kind: String,
    pub document_id: Uuid,
    pub number: String,
    /// The sales order number or the receipt reference.
    pub reference: Option<String>,
    /// Added to what the customer owes (invoices) or taken off it (negative: receipts and voids).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
    /// Owed by the customer after this line.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub balance: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ArStatement {
    pub customer_id: Uuid,
    pub customer_name: String,
    pub currency: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Owed before `from`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub opening_balance: Decimal,
    pub lines: Vec<ArStatementRow>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub closing_balance: Decimal,
}

/// Posted invoices add to the balance owed; voids and posted receipts reduce it.
pub async fn statement(
    c: &mut PgConnection,
    customer_id: Uuid,
    p: &StatementParams,
) -> Result<ArStatement, ApiError> {
    if p.to < p.from {
        return Err(bad("to must not be before from"));
    }
    let name: String = sqlx::query_scalar("SELECT name FROM customers WHERE id = $1")
        .bind(customer_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("customer"))?;
    let rows: Vec<(NaiveDate, String, Uuid, String, Option<String>, Decimal)> = sqlx::query_as(
        "SELECT * FROM (
           SELECT i.invoice_date AS d, 'invoice' AS kind, i.id, i.number, so.number AS reference, i.total AS amount
             FROM customer_invoices i JOIN sales_orders so ON so.tenant_id = i.tenant_id AND so.id = i.sales_order_id
            WHERE i.status IN ('posted', 'void') AND i.company_id = $1 AND i.customer_id = $2 AND i.currency = $3
           UNION ALL
           SELECT i.voided_at::date, 'void', i.id, i.number, so.number, -i.total
             FROM customer_invoices i JOIN sales_orders so ON so.tenant_id = i.tenant_id AND so.id = i.sales_order_id
            WHERE i.status = 'void' AND i.company_id = $1 AND i.customer_id = $2 AND i.currency = $3
           UNION ALL
           SELECT receipt_date, 'receipt', id, number, reference, -amount
             FROM customer_receipts WHERE status = 'posted' AND company_id = $1 AND customer_id = $2 AND currency = $3
         ) x ORDER BY d, kind, number",
    )
    .bind(p.company_id)
    .bind(customer_id)
    .bind(&p.currency)
    .fetch_all(&mut *c)
    .await?;
    let opening: Decimal = rows.iter().filter(|r| r.0 < p.from).map(|r| r.5).sum();
    let mut balance = opening;
    let mut lines = Vec::new();
    for r in rows.into_iter().filter(|r| r.0 >= p.from && r.0 <= p.to) {
        balance += r.5;
        lines.push(ArStatementRow {
            date: r.0,
            kind: r.1,
            document_id: r.2,
            number: r.3,
            reference: r.4,
            amount: r.5,
            balance,
        });
    }
    Ok(ArStatement {
        customer_id,
        customer_name: name,
        currency: p.currency.clone(),
        from: p.from,
        to: p.to,
        opening_balance: opening,
        lines,
        closing_balance: balance,
    })
}
