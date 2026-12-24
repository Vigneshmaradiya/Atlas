//! Accounts payable, part 1 (ADR 0015): account mapping, match tolerance, supplier invoices and the three-way match.
//! Payments and reports are in [`crate::payments`]. No compliance claim for any country; tax is carried as data only.
//!
//! Finance never reads procurement tables (ADR 0012). The caller passes what the order and its receipts say as
//! [`PoFacts`]; the API layer builds it from the procurement crate.
use crate::bad;
use crate::journal::{self, EntryInput, LineInput, ReverseInput};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// Money is rounded to 2 places, half away from zero, like the order lines.
pub(crate) fn r2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

// ---- Matching inputs from procurement ----

/// What one purchase order line says. Quantities are in the order line's own unit.
#[derive(Debug, Clone)]
pub struct PoFact {
    pub line_no: i32,
    pub product_id: Uuid,
    pub ordered: Decimal,
    pub received: Decimal,
    pub unit_price: Decimal,
    /// The order line's ad-hoc rate in percent (used when it names no code or group).
    pub tax_rate: Decimal,
    /// The order line's tax selection (ADR 0020); an invoice line starts from it.
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
}

/// What the order and its goods receipts say, passed in by the API layer.
#[derive(Debug, Clone)]
pub struct PoFacts {
    pub purchase_order_id: Uuid,
    pub company_id: Uuid,
    pub supplier_id: Uuid,
    pub currency: String,
    /// The order's status, e.g. `approved`.
    pub status: String,
    pub lines: Vec<PoFact>,
}

// ---- Settings ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AccountSettings {
    pub company_id: Uuid,
    /// Credited when an invoice is posted, debited when it is paid. A liability account.
    pub payable_account_id: Option<Uuid>,
    /// Goods received not invoiced (clearing). Debited for the part of an invoice covered by receipts. A liability account.
    pub grni_account_id: Option<Uuid>,
    /// Debited for the rest of an invoice (not yet received, and tax carried as data). An expense account.
    pub expense_account_id: Option<Uuid>,
    /// Credited when a payment is posted. An asset account.
    pub bank_account_id: Option<Uuid>,
    /// Receivables (ADR 0017): debited when a customer invoice is posted, credited by a receipt. An asset account.
    pub receivable_account_id: Option<Uuid>,
    /// Receivables: credited when a customer invoice is posted. An income account.
    pub revenue_account_id: Option<Uuid>,
    /// Realised exchange gain (ADR 0033), credited when a foreign-currency settlement is better than booked. An income account.
    pub fx_gain_account_id: Option<Uuid>,
    /// Realised exchange loss, debited when it is worse. An expense account without a mandatory cost centre.
    pub fx_loss_account_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AccountSettingsInput {
    pub company_id: Uuid,
    pub payable_account_id: Option<Uuid>,
    pub grni_account_id: Option<Uuid>,
    pub expense_account_id: Option<Uuid>,
    pub bank_account_id: Option<Uuid>,
    pub receivable_account_id: Option<Uuid>,
    pub revenue_account_id: Option<Uuid>,
    pub fx_gain_account_id: Option<Uuid>,
    pub fx_loss_account_id: Option<Uuid>,
}

pub async fn get_account_settings(
    c: &mut PgConnection,
    company_id: Uuid,
) -> Result<AccountSettings, ApiError> {
    let s: Option<AccountSettings> = sqlx::query_as(
        "SELECT company_id, payable_account_id, grni_account_id, expense_account_id, bank_account_id,
                receivable_account_id, revenue_account_id, fx_gain_account_id, fx_loss_account_id FROM finance_account_settings WHERE company_id = $1",
    )
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(s.unwrap_or(AccountSettings {
        company_id,
        payable_account_id: None,
        grni_account_id: None,
        expense_account_id: None,
        bank_account_id: None,
        receivable_account_id: None,
        revenue_account_id: None,
        fx_gain_account_id: None,
        fx_loss_account_id: None,
    }))
}

async fn check_account(
    c: &mut PgConnection,
    company: Uuid,
    id: Option<Uuid>,
    what: &str,
    ty: &str,
) -> Result<(), ApiError> {
    let Some(id) = id else { return Ok(()) };
    let a: Option<(Uuid, String, bool, bool)> = sqlx::query_as(
        "SELECT company_id, account_type, postable, active FROM accounts WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    match a {
        Some((co, t, true, true)) if co == company && t == ty => Ok(()),
        _ => Err(bad(format!(
            "{what} must be an active, postable {ty} account of this company"
        ))),
    }
}

/// Replaces the mapping for a company; a missing account clears that entry (posting then refuses).
pub async fn put_account_settings(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: AccountSettingsInput,
) -> Result<AccountSettings, ApiError> {
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM companies WHERE id = $1)")
        .bind(i.company_id)
        .fetch_one(&mut *c)
        .await?;
    if !ok {
        return Err(bad("company does not exist"));
    }
    check_account(
        c,
        i.company_id,
        i.payable_account_id,
        "payable account",
        "liability",
    )
    .await?;
    check_account(
        c,
        i.company_id,
        i.grni_account_id,
        "goods-received-not-invoiced account",
        "liability",
    )
    .await?;
    check_account(
        c,
        i.company_id,
        i.expense_account_id,
        "purchase expense account",
        "expense",
    )
    .await?;
    check_account(c, i.company_id, i.bank_account_id, "bank account", "asset").await?;
    check_account(
        c,
        i.company_id,
        i.receivable_account_id,
        "receivable account",
        "asset",
    )
    .await?;
    check_account(
        c,
        i.company_id,
        i.revenue_account_id,
        "revenue account",
        "income",
    )
    .await?;
    check_account(
        c,
        i.company_id,
        i.fx_gain_account_id,
        "exchange gain account",
        "income",
    )
    .await?;
    check_account(
        c,
        i.company_id,
        i.fx_loss_account_id,
        "exchange loss account",
        "expense",
    )
    .await?;
    if let Some(loss) = i.fx_loss_account_id {
        let needs: bool =
            sqlx::query_scalar("SELECT requires_cost_centre FROM accounts WHERE id = $1")
                .bind(loss)
                .fetch_one(&mut *c)
                .await?;
        if needs {
            return Err(bad(
                "the exchange loss account must not require a cost centre",
            ));
        }
    }
    sqlx::query(
        "INSERT INTO finance_account_settings (tenant_id, company_id, payable_account_id, grni_account_id, expense_account_id, bank_account_id, updated_by,
           receivable_account_id, revenue_account_id, fx_gain_account_id, fx_loss_account_id)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
         ON CONFLICT (tenant_id, company_id) DO UPDATE SET payable_account_id = $2, grni_account_id = $3,
           expense_account_id = $4, bank_account_id = $5, updated_by = $6, updated_at = now(),
           receivable_account_id = $7, revenue_account_id = $8, fx_gain_account_id = $9, fx_loss_account_id = $10",
    )
    .bind(i.company_id)
    .bind(i.payable_account_id)
    .bind(i.grni_account_id)
    .bind(i.expense_account_id)
    .bind(i.bank_account_id)
    .bind(actor.user_id)
    .bind(i.receivable_account_id)
    .bind(i.revenue_account_id)
    .bind(i.fx_gain_account_id)
    .bind(i.fx_loss_account_id)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "finance_account_settings.updated",
            "company",
            i.company_id,
            json!({ "payable": i.payable_account_id, "grni": i.grni_account_id,
                    "expense": i.expense_account_id, "bank": i.bank_account_id,
                    "receivable": i.receivable_account_id, "revenue": i.revenue_account_id,
                    "fx_gain": i.fx_gain_account_id, "fx_loss": i.fx_loss_account_id }),
        )
        .await?;
    get_account_settings(c, i.company_id).await
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApSettings {
    /// 0-100, at most 2 decimal places. Allowed excess of invoiced over received quantity, and allowed difference
    /// of invoiced from ordered unit price, in percent. Default 0 (exact match).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "0")]
    pub match_tolerance_percent: Decimal,
}

pub async fn tolerance(c: &mut PgConnection) -> Result<Decimal, ApiError> {
    let t: Option<Decimal> =
        sqlx::query_scalar("SELECT match_tolerance_percent FROM finance_ap_settings")
            .fetch_optional(&mut *c)
            .await?;
    Ok(t.unwrap_or(Decimal::ZERO))
}

pub async fn put_tolerance(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    s: ApSettings,
) -> Result<ApSettings, ApiError> {
    let t = s.match_tolerance_percent;
    if t.is_sign_negative() || t > Decimal::from(100) || t.normalize().scale() > 2 {
        return Err(bad(
            "tolerance is 0-100 percent with at most 2 decimal places",
        ));
    }
    sqlx::query(
        "INSERT INTO finance_ap_settings (tenant_id, match_tolerance_percent, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
         ON CONFLICT (tenant_id) DO UPDATE SET match_tolerance_percent = $1, updated_by = $2, updated_at = now()",
    )
    .bind(t)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    atlas_audit::record(
        c,
        atlas_audit::Entry {
            actor: Some(actor.user_id),
            action: "finance_ap_settings.updated",
            entity_type: "tenant",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "tolerance": t.to_string() }),
        },
    )
    .await?;
    Ok(ApSettings {
        match_tolerance_percent: t,
    })
}

// ---- Invoices ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct InvoiceLineInput {
    /// The purchase order line this invoice line is for.
    pub po_line_no: i32,
    /// At most 4 decimal places, in the order line's unit.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "10")]
    pub quantity: Decimal,
    /// Invoiced unit price, at most 4 decimal places.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "2.50")]
    pub unit_price: Decimal,
    /// An input tax code instead of the order line's tax (ADR 0020).
    pub tax_code_id: Option<Uuid>,
    /// An input tax group instead of the order line's tax.
    pub tax_group_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct InvoiceInput {
    pub purchase_order_id: Uuid,
    /// The supplier's own invoice number, 1-50 characters, unique per supplier.
    pub supplier_invoice_number: String,
    pub invoice_date: NaiveDate,
    /// On or after the invoice date.
    pub due_date: NaiveDate,
    /// 1 invoice-currency unit in base-currency units (ADR 0030). Default: the rate of the order. Only a draft can change it.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    pub lines: Vec<InvoiceLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct InvoiceHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    /// Internal number, per company.
    pub number: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub supplier_invoice_number: String,
    pub purchase_order_id: Uuid,
    pub purchase_order_number: String,
    pub invoice_date: NaiveDate,
    pub due_date: NaiveDate,
    pub currency: String,
    /// The company's base currency, the invoice's frozen rate to it and the total in it (ADR 0030).
    pub base_currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub exchange_rate: Decimal,
    /// draft, posted or cancelled.
    pub status: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    /// Carried from the order lines' tax rates as data.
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
    /// Sum of posted payments allocated to this invoice.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub paid: Decimal,
    /// Still to pay: total minus paid for a posted invoice, otherwise 0.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub open: Decimal,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub posted_by: Option<Uuid>,
    pub posted_at: Option<DateTime<Utc>>,
    /// The journal entry written when the invoice was posted.
    pub journal_entry_id: Option<Uuid>,
    /// Set when posting overrode a failed match.
    pub match_override_reason: Option<String>,
    pub match_overridden_by: Option<Uuid>,
    pub cancelled_by: Option<Uuid>,
    pub cancelled_at: Option<DateTime<Utc>>,
    /// The reversing journal entry written on cancellation.
    pub cancel_entry_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct InvoiceLine {
    pub line_no: i32,
    pub po_line_no: i32,
    pub product_id: Uuid,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub line_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_amount: Decimal,
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Invoice {
    pub header: InvoiceHeader,
    pub lines: Vec<InvoiceLine>,
    /// What each line was taxed with, per code (the snapshot taken when the invoice was entered).
    pub taxes: Vec<atlas_tax::LineTaxRow>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InvoicePage {
    pub items: Vec<InvoiceHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct InvoiceListParams {
    pub company_id: Option<Uuid>,
    pub supplier_id: Option<Uuid>,
    /// draft, posted or cancelled.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

/// Header columns plus what has been paid, from posted payments only.
macro_rules! select {
    () => {
        "SELECT i.id, i.company_id, i.number, i.supplier_id, s.name AS supplier_name, i.supplier_invoice_number,
        i.purchase_order_id, po.number AS purchase_order_number, i.invoice_date, i.due_date, i.currency, co.base_currency, i.exchange_rate, i.status,
        i.subtotal, i.tax_total, i.total, round(i.total * i.exchange_rate, bc.minor_units) AS base_total, pd.paid,
        CASE WHEN i.status = 'posted' THEN i.total - pd.paid ELSE 0 END AS open,
        i.created_by, i.created_at, i.posted_by, i.posted_at, i.journal_entry_id, i.match_override_reason,
        i.match_overridden_by, i.cancelled_by, i.cancelled_at, i.cancel_entry_id
   FROM supplier_invoices i
   JOIN suppliers s ON s.tenant_id = i.tenant_id AND s.id = i.supplier_id
   JOIN purchase_orders po ON po.tenant_id = i.tenant_id AND po.id = i.purchase_order_id
   JOIN companies co ON co.tenant_id = i.tenant_id AND co.id = i.company_id
   JOIN currencies bc ON bc.code = co.base_currency
   CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM payment_allocations a
        JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted') pd"
    };
}
pub(crate) use select;

fn check_qty_price(n: usize, q: Decimal, p: Decimal) -> Result<(), ApiError> {
    let limit = Decimal::from(1_000_000_000_000_i64);
    if q <= Decimal::ZERO || q >= limit {
        return Err(bad(format!("line {n}: quantity must be greater than 0")));
    }
    if p.is_sign_negative() || p >= limit {
        return Err(bad(format!("line {n}: unit price must be 0 or more")));
    }
    if q.normalize().scale() > 4 || p.normalize().scale() > 4 {
        return Err(bad(format!("line {n}: at most 4 decimal places")));
    }
    Ok(())
}

/// Writes a draft invoice against an approved order. Tax per line is the order line's rate applied to the invoiced
/// amount. Entering needs `supplier_invoice.write`; a different person posts it.
pub async fn create_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: InvoiceInput,
    facts: &PoFacts,
) -> Result<Invoice, ApiError> {
    let sin = input.supplier_invoice_number.trim();
    if sin.is_empty() || sin.chars().count() > 50 {
        return Err(bad("supplier invoice number must be 1-50 characters"));
    }
    if input.due_date < input.invoice_date {
        return Err(bad("due date must not be before the invoice date"));
    }
    if input.lines.is_empty() || input.lines.len() > 200 {
        return Err(bad("an invoice needs 1-200 lines"));
    }
    if !["approved", "partially_received", "received"].contains(&facts.status.as_str()) {
        return Err(ApiError::Conflict(
            "only an approved purchase order can be invoiced".into(),
        ));
    }
    let mut rows = Vec::new();
    let mut ins = Vec::new();
    for (i, l) in input.lines.iter().enumerate() {
        let n = i + 1;
        check_qty_price(n, l.quantity, l.unit_price)?;
        if input.lines[..i]
            .iter()
            .any(|o| o.po_line_no == l.po_line_no)
        {
            return Err(bad(format!(
                "line {n}: order line {} is listed twice",
                l.po_line_no
            )));
        }
        let f = facts
            .lines
            .iter()
            .find(|f| f.line_no == l.po_line_no)
            .ok_or_else(|| bad(format!("line {n}: the order has no line {}", l.po_line_no)))?;
        let total = r2(l.quantity * l.unit_price);
        // The invoice line's own code or group, else the order line's code or group, else its ad-hoc rate (ADR 0020).
        let own = l.tax_code_id.is_some() || l.tax_group_id.is_some();
        let (code, group) = if own {
            (l.tax_code_id, l.tax_group_id)
        } else {
            (f.tax_code_id, f.tax_group_id)
        };
        ins.push(atlas_tax::LineIn {
            product_id: f.product_id,
            amount: total,
            sel: atlas_tax::Selection {
                tax_code_id: code,
                tax_group_id: group,
                tax_rate: (code.is_none() && group.is_none() && f.tax_rate > Decimal::ZERO)
                    .then_some(f.tax_rate),
            },
        });
        rows.push((f.product_id, total));
    }
    // Purchase prices are never tax-inclusive in this slice.
    let taxes = atlas_tax::compute_lines(
        c,
        atlas_tax::Side::Input,
        facts.supplier_id,
        input.invoice_date,
        &ins,
        false,
    )
    .await?;
    let subtotal: Decimal = rows.iter().map(|r| r.1).sum();
    let tax: Decimal = taxes.iter().map(|t| t.tax).sum();
    if subtotal + tax <= Decimal::ZERO {
        return Err(bad("the invoice total must be greater than 0"));
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM supplier_invoices WHERE supplier_id = $1 AND supplier_invoice_number = $2)",
    )
    .bind(facts.supplier_id)
    .bind(sin)
    .fetch_one(&mut *c)
    .await?;
    if taken {
        return Err(ApiError::Conflict(
            "this supplier already has an invoice with that number".into(),
        ));
    }
    let order_rate: Decimal =
        sqlx::query_scalar("SELECT exchange_rate FROM purchase_orders WHERE id = $1")
            .bind(facts.purchase_order_id)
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
        "INSERT INTO supplier_invoices (tenant_id, company_id, number, supplier_id, supplier_invoice_number, purchase_order_id,
           invoice_date, due_date, currency, subtotal, tax_total, total, created_by, exchange_rate)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
         RETURNING id",
    )
    .bind(facts.company_id)
    .bind(&number)
    .bind(facts.supplier_id)
    .bind(sin)
    .bind(facts.purchase_order_id)
    .bind(input.invoice_date)
    .bind(input.due_date)
    .bind(&facts.currency)
    .bind(subtotal)
    .bind(tax)
    .bind(subtotal + tax)
    .bind(actor.user_id)
    .bind(rate)
    .fetch_one(&mut *c)
    .await?;
    for (i, l) in input.lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO supplier_invoice_lines (tenant_id, invoice_id, line_no, po_line_no, product_id, quantity, unit_price, tax_amount,
               tax_code_id, tax_group_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(l.po_line_no)
        .bind(rows[i].0)
        .bind(l.quantity)
        .bind(l.unit_price)
        .bind(taxes[i].tax)
        .bind(taxes[i].tax_code_id)
        .bind(taxes[i].tax_group_id)
        .execute(&mut *c)
        .await?;
        atlas_tax::write_parts(
            c,
            atlas_tax::Doc::SupplierInvoice,
            id,
            i as i32 + 1,
            &taxes[i].parts,
        )
        .await?;
    }
    actor
        .record(
            c,
            "supplier_invoice.created",
            "supplier_invoice",
            id,
            json!({ "number": number, "supplier_invoice_number": sin, "total": (subtotal + tax).to_string() }),
        )
        .await?;
    get_invoice(c, id).await
}

pub async fn get_invoice(c: &mut PgConnection, id: Uuid) -> Result<Invoice, ApiError> {
    let header: InvoiceHeader = sqlx::query_as(concat!(select!(), " WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("supplier invoice"))?;
    let lines = sqlx::query_as(
        "SELECT line_no, po_line_no, product_id, quantity, unit_price, line_total, tax_amount, tax_code_id, tax_group_id
           FROM supplier_invoice_lines WHERE invoice_id = $1 ORDER BY line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let taxes = atlas_tax::line_taxes(c, atlas_tax::Doc::SupplierInvoice, id).await?;
    Ok(Invoice {
        header,
        lines,
        taxes,
    })
}

pub async fn list_invoices(
    c: &mut PgConnection,
    p: &InvoiceListParams,
) -> Result<InvoicePage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if p.status
        .as_deref()
        .is_some_and(|s| !["draft", "posted", "cancelled"].contains(&s))
    {
        return Err(bad("unknown status"));
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM supplier_invoices i WHERE ($1::uuid IS NULL OR i.company_id = $1)
           AND ($2::uuid IS NULL OR i.supplier_id = $2) AND ($3::text IS NULL OR i.status = $3)",
    )
    .bind(p.company_id)
    .bind(p.supplier_id)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        select!(),
        " WHERE ($1::uuid IS NULL OR i.company_id = $1) AND ($2::uuid IS NULL OR i.supplier_id = $2)
            AND ($3::text IS NULL OR i.status = $3)
          ORDER BY i.created_at DESC, i.number DESC LIMIT $4 OFFSET $5"
    ))
    .bind(p.company_id)
    .bind(p.supplier_id)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(InvoicePage {
        items,
        total,
        limit,
        offset,
    })
}

// ---- Three-way match ----

#[derive(Debug, Serialize, ToSchema)]
pub struct MatchLine {
    pub line_no: i32,
    pub po_line_no: i32,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub ordered: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub received: Decimal,
    /// On other posted invoices for the same order line.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub previously_invoiced: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub invoiced: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub ordered_unit_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub invoiced_unit_price: Decimal,
    /// Part of the invoiced quantity that receipts cover and no earlier invoice has used; it clears GRNI.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub covered_quantity: Decimal,
    /// Empty when the line matches.
    pub issues: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MatchResult {
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tolerance_percent: Decimal,
    pub matched: bool,
    pub lines: Vec<MatchLine>,
}

/// Compares an invoice with the order and receipts. Quantities: invoiced (with earlier posted invoices) must not
/// exceed received or ordered, plus the tolerance. Price: must be within the tolerance of the ordered price.
pub async fn match_invoice(
    c: &mut PgConnection,
    id: Uuid,
    facts: &PoFacts,
) -> Result<MatchResult, ApiError> {
    let inv = get_invoice(c, id).await?;
    if inv.header.purchase_order_id != facts.purchase_order_id {
        return Err(bad("the facts are for another purchase order"));
    }
    let tol = tolerance(c).await?;
    let factor = Decimal::ONE + tol / Decimal::from(100);
    let mut lines = Vec::new();
    for l in &inv.lines {
        let f = facts
            .lines
            .iter()
            .find(|f| f.line_no == l.po_line_no)
            .ok_or_else(|| bad("the order has no such line"))?;
        let prev: Decimal = sqlx::query_scalar(
            "SELECT COALESCE(sum(l.quantity), 0) FROM supplier_invoice_lines l
               JOIN supplier_invoices i ON i.tenant_id = l.tenant_id AND i.id = l.invoice_id
              WHERE i.purchase_order_id = $1 AND l.po_line_no = $2 AND i.status = 'posted' AND i.id <> $3",
        )
        .bind(facts.purchase_order_id)
        .bind(l.po_line_no)
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
        let mut issues = Vec::new();
        if prev + l.quantity > f.received * factor {
            issues.push(format!(
                "invoiced quantity {} exceeds received {}",
                prev + l.quantity,
                f.received
            ));
        }
        if prev + l.quantity > f.ordered * factor {
            issues.push(format!(
                "invoiced quantity {} exceeds ordered {}",
                prev + l.quantity,
                f.ordered
            ));
        }
        if (l.unit_price - f.unit_price).abs() > f.unit_price * tol / Decimal::from(100) {
            issues.push(format!(
                "unit price {} differs from ordered {}",
                l.unit_price, f.unit_price
            ));
        }
        let covered = (f.received - prev).max(Decimal::ZERO).min(l.quantity);
        lines.push(MatchLine {
            line_no: l.line_no,
            po_line_no: l.po_line_no,
            ordered: f.ordered,
            received: f.received,
            previously_invoiced: prev,
            invoiced: l.quantity,
            ordered_unit_price: f.unit_price,
            invoiced_unit_price: l.unit_price,
            covered_quantity: covered,
            issues,
        });
    }
    Ok(MatchResult {
        tolerance_percent: tol,
        matched: lines.iter().all(|l| l.issues.is_empty()),
        lines,
    })
}

// ---- Posting and cancelling ----

pub(crate) struct Mapping {
    pub payable: Uuid,
    pub grni: Option<Uuid>,
    pub expense: Option<Uuid>,
    pub bank: Option<Uuid>,
}

/// Refuses (409) unless the accounts a posting needs are mapped for the company.
pub(crate) async fn require_mapping(
    c: &mut PgConnection,
    company: Uuid,
    need_invoice: bool,
) -> Result<Mapping, ApiError> {
    let s = get_account_settings(c, company).await?;
    let missing = |what: &str| {
        ApiError::Conflict(format!(
            "set the {what} in the finance account settings first"
        ))
    };
    let payable = s
        .payable_account_id
        .ok_or_else(|| missing("payable account"))?;
    if need_invoice {
        s.grni_account_id
            .ok_or_else(|| missing("goods-received-not-invoiced account"))?;
        s.expense_account_id
            .ok_or_else(|| missing("purchase expense account"))?;
    } else {
        s.bank_account_id.ok_or_else(|| missing("bank account"))?;
    }
    Ok(Mapping {
        payable,
        grni: s.grni_account_id,
        expense: s.expense_account_id,
        bank: s.bank_account_id,
    })
}

fn workflow_doc_of(h: &InvoiceHeader) -> atlas_workflow::Doc<'static> {
    atlas_workflow::Doc {
        doc_type: "supplier_invoice",
        id: h.id,
        creator: h.created_by,
        open: h.status == "draft",
        settled: h.status != "draft",
        ctx: atlas_workflow::Ctx {
            amount: Some(h.total),
            currency: Some(h.currency.clone()),
            company_id: Some(h.company_id),
            warehouse_id: None,
        },
    }
}

/// The invoice as the workflow engine sees it (ADR 0019).
pub async fn workflow_doc(
    c: &mut PgConnection,
    id: Uuid,
) -> Result<atlas_workflow::Doc<'static>, ApiError> {
    Ok(workflow_doc_of(&get_invoice(c, id).await?.header))
}

/// Posts a draft invoice: runs the match, writes and posts the journal entry (debit GRNI for the received part,
/// debit expense for the rest, debit input tax per code, credit payable) in this transaction. A failed match is refused (409)
/// unless `override_reason` is given and `may_override` is true (the API checks the dedicated permission); the
/// override and its reason are recorded. The journal entry is created in the name of the person who entered the
/// invoice so that the poster, a different person, can post it.
pub async fn post_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    facts: &PoFacts,
    override_reason: Option<&str>,
    may_override: bool,
) -> Result<Invoice, ApiError> {
    // Locks every invoice of the order so two postings for one order cannot both pass the match.
    let rows: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM supplier_invoices WHERE purchase_order_id = $1 ORDER BY id FOR UPDATE",
    )
    .bind(facts.purchase_order_id)
    .fetch_all(&mut *c)
    .await?;
    if !rows.iter().any(|r| r.0 == id) {
        return Err(ApiError::NotFound("supplier invoice"));
    }
    let inv = get_invoice(c, id).await?;
    let h = &inv.header;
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
    let doc = workflow_doc_of(h);
    if atlas_workflow::governs(c, &doc).await?
        && !atlas_workflow::is_approved(c, doc.doc_type, id).await?
    {
        return Err(ApiError::Conflict(
            "this invoice needs its workflow approval before it can be posted".into(),
        ));
    }
    let map = require_mapping(c, h.company_id, true).await?;
    let m = match_invoice(c, id, facts).await?;
    let reason = override_reason.map(str::trim).filter(|r| !r.is_empty());
    let mut overridden = None;
    if !m.matched {
        let issues: Vec<String> = m
            .lines
            .iter()
            .flat_map(|l| {
                l.issues
                    .iter()
                    .map(move |i| format!("line {}: {i}", l.line_no))
            })
            .collect();
        match reason {
            None => {
                return Err(ApiError::Conflict(format!(
                    "three-way match failed ({}); an override with a reason is needed",
                    issues.join("; ")
                )))
            }
            Some(_) if !may_override => return Err(ApiError::Forbidden),
            Some(r) => {
                if r.chars().count() > 500 {
                    return Err(bad("the override reason is at most 500 characters"));
                }
                overridden = Some((r, issues));
            }
        }
    }
    // The booking number is taken here, at issue, inside this transaction (ADR 0029); it needs an open fiscal year.
    let number = crate::fiscal::issue(
        c,
        "supplier_invoices",
        id,
        h.company_id,
        "supplier_invoice",
        "SI",
        h.invoice_date,
        &h.number,
    )
    .await?;
    // Received-and-uninvoiced value clears GRNI; everything else (not yet received, tax) goes to expense.
    let grni: Decimal = m
        .lines
        .iter()
        .zip(&inv.lines)
        .map(|(ml, l)| r2(ml.covered_quantity * l.unit_price))
        .sum();
    let grni = grni.min(h.subtotal);
    // Coded tax is debited to its input tax account, one line per code (ADR 0020); ad-hoc tax stays in expense.
    let tax_lines =
        atlas_tax::postings(c, atlas_tax::Doc::SupplierInvoice, id, h.company_id).await?;
    let coded: Decimal = tax_lines.iter().map(|t| t.amount).sum();
    let expense = h.total - grni - coded;
    // Lines carry their own rate: goods received were valued at the order's rate, so GRNI clears at it; everything else uses
    // the invoice's. Purchase expense (index 1) takes the rounding remainder, and any rate difference, in the base currency (ADR 0030).
    let order_rate: Decimal =
        sqlx::query_scalar("SELECT exchange_rate FROM purchase_orders WHERE id = $1")
            .bind(h.purchase_order_id)
            .fetch_one(&mut *c)
            .await?;
    let mut lines = Vec::new();
    for (acct, amt, what, rate) in [
        (map.grni, grni, "goods received not invoiced", order_rate),
        (map.expense, expense, "purchase expense", h.exchange_rate),
    ] {
        lines.push((
            LineInput {
                account_id: acct.expect("checked by require_mapping"),
                debit: amt.max(Decimal::ZERO),
                credit: Decimal::ZERO,
                description: Some(what.into()),
                cost_centre_id: None,
            },
            rate,
        ));
    }
    for t in &tax_lines {
        lines.push((
            LineInput {
                account_id: t.account_id,
                debit: t.amount,
                credit: Decimal::ZERO,
                description: Some(format!("input tax {}", t.code)),
                cost_centre_id: None,
            },
            h.exchange_rate,
        ));
    }
    lines.push((
        LineInput {
            account_id: map.payable,
            debit: Decimal::ZERO,
            credit: h.total,
            description: Some(format!("supplier invoice {}", h.supplier_invoice_number)),
            cost_centre_id: None,
        },
        h.exchange_rate,
    ));
    let base = atlas_currency::base_currency(c, h.company_id).await?;
    atlas_currency::check_postable_rate(&h.currency, &base, h.exchange_rate)?;
    let (currency, lines) =
        crate::fx::to_base_entry(c, h.company_id, &h.currency, lines, 1).await?;
    let entry = EntryInput {
        company_id: h.company_id,
        entry_date: h.invoice_date,
        currency,
        memo: Some(format!("Supplier invoice {number}")),
        lines,
    };
    let je = journal::insert_entry(c, actor, &entry, None, h.created_by).await?;
    journal::post(c, actor, je).await?;
    sqlx::query(
        "UPDATE supplier_invoices SET status = 'posted', posted_by = $2, posted_at = now(), journal_entry_id = $3,
           match_override_reason = $4, match_overridden_by = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(je)
    .bind(overridden.as_ref().map(|o| o.0))
    .bind(overridden.as_ref().map(|_| actor.user_id))
    .execute(&mut *c)
    .await?;
    if let Some((r, issues)) = &overridden {
        actor
            .record(
                c,
                "supplier_invoice.match_overridden",
                "supplier_invoice",
                id,
                json!({ "reason": r, "issues": issues }),
            )
            .await?;
    }
    actor
        .record(
            c,
            "supplier_invoice.posted",
            "supplier_invoice",
            id,
            json!({ "number": number, "journal_entry_id": je, "total": h.total.to_string() }),
        )
        .await?;
    get_invoice(c, id).await
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CancelInput {
    /// Date of the reversing entry; default today. It posts into the open period covering this date.
    pub entry_date: Option<NaiveDate>,
}

/// Cancels a posted invoice by reversal: a linked reversing journal entry is written and posted, the invoice is
/// marked cancelled and never edited otherwise. Refused (409) once a posted payment is allocated to it, and when the
/// canceller is the person who posted it (the reversal is created in the poster's name, a different person posts it).
pub async fn cancel_invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: CancelInput,
) -> Result<Invoice, ApiError> {
    let row: Option<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT status, posted_by, journal_entry_id FROM supplier_invoices WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, posted_by, je) = row.ok_or(ApiError::NotFound("supplier invoice"))?;
    let (Some(posted_by), Some(je), "posted") = (posted_by, je, status.as_str()) else {
        return Err(ApiError::Conflict(
            "only a posted invoice can be cancelled".into(),
        ));
    };
    if posted_by == actor.user_id {
        return Err(ApiError::Conflict(
            "the person who posted an invoice cannot cancel it".into(),
        ));
    }
    let paid: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payment_allocations a JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
          WHERE a.invoice_id = $1 AND p.status = 'posted')",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if paid {
        return Err(ApiError::Conflict(
            "the invoice has payments; it cannot be cancelled".into(),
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
    sqlx::query(
        "UPDATE supplier_invoices SET status = 'cancelled', cancelled_by = $2, cancelled_at = now(), cancel_entry_id = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(rev.header.id)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "supplier_invoice.cancelled",
            "supplier_invoice",
            id,
            json!({ "reversal_entry_id": rev.header.id }),
        )
        .await?;
    get_invoice(c, id).await
}

/// Days before the due date from which an unpaid invoice is "due soon".
pub const DUE_SOON_DAYS: i32 = 3;

/// The time-based sweep: tells holders of `payment.write` about posted invoices with an open balance that are
/// due within [`DUE_SOON_DAYS`] days of `today` or already overdue. There is no event for "a day passed", so the worker
/// runs this on a tenant transaction; the dedupe key makes running it again (or every hour) harmless. Returns how many
/// notifications were written. `today` is passed in so tests do not depend on the clock.
pub async fn notify_due(c: &mut PgConnection, today: NaiveDate) -> Result<u64, ApiError> {
    let rows: Vec<(Uuid, String, String, NaiveDate, Decimal, String)> = sqlx::query_as(
        "SELECT i.id, i.number, s.name, i.due_date, i.total - pd.paid, i.currency
           FROM supplier_invoices i
           JOIN suppliers s ON s.tenant_id = i.tenant_id AND s.id = i.supplier_id
           CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM payment_allocations a
                JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
                WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted') pd
          WHERE i.status = 'posted' AND i.total - pd.paid > 0 AND i.due_date <= $1 + $2",
    )
    .bind(today)
    .bind(DUE_SOON_DAYS)
    .fetch_all(&mut *c)
    .await?;
    let mut sent = 0;
    for (id, number, supplier, due, open, currency) in rows {
        let (kind, key, title) = if due < today {
            (
                "invoice_overdue",
                format!("invoice-overdue:{id}"),
                format!("Invoice {number} is overdue"),
            )
        } else {
            (
                "invoice_due",
                format!("invoice-due:{id}"),
                format!("Invoice {number} is due soon"),
            )
        };
        sent += atlas_notifications::notify_holders(
            c,
            "payment.write",
            None,
            &[],
            &atlas_notifications::Note {
                kind,
                title: &title,
                body: &format!("{supplier}: {open} {currency} open, due {due}."),
                link: &format!("/supplier-invoices/{id}"),
                source_type: "supplier_invoice",
                source_id: id,
                dedupe_key: Some(&key),
            },
        )
        .await?;
    }
    Ok(sent)
}
