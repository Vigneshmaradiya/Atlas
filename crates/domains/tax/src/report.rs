//! The tax summary (ADR 0043): output tax, input tax and net payable per code for a date range, from the snapshot rows of
//! posted invoices. A document counts at the date of its posting entry; a voided or cancelled one also counts negatively at
//! the date of its reversing entry, so each code's total equals the movement on its tax account.
use atlas_errors::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Every counted tax row: the original (sign 1) and, for a reversed document, the reversal (sign -1).
const SOURCE: &str = "
  SELECT 'customer_invoice' AS doc_type, i.id AS doc_id, i.number, i.company_id, 'output' AS kind, e.entry_date AS d, 1 AS sign,
         t.tax_code_id, t.code, t.rate, t.base, t.amount
    FROM customer_invoice_line_taxes t JOIN customer_invoices i ON i.tenant_id = t.tenant_id AND i.id = t.invoice_id
    JOIN journal_entries e ON e.tenant_id = i.tenant_id AND e.id = i.journal_entry_id
   WHERE i.status IN ('posted', 'void')
  UNION ALL
  SELECT 'customer_invoice', i.id, i.number, i.company_id, 'output', e.entry_date, -1, t.tax_code_id, t.code, t.rate, t.base, t.amount
    FROM customer_invoice_line_taxes t JOIN customer_invoices i ON i.tenant_id = t.tenant_id AND i.id = t.invoice_id
    JOIN journal_entries e ON e.tenant_id = i.tenant_id AND e.id = i.void_entry_id
   WHERE i.status = 'void'
  UNION ALL
  SELECT 'supplier_invoice', i.id, i.number, i.company_id, 'input', e.entry_date, 1, t.tax_code_id, t.code, t.rate, t.base, t.amount
    FROM supplier_invoice_line_taxes t JOIN supplier_invoices i ON i.tenant_id = t.tenant_id AND i.id = t.invoice_id
    JOIN journal_entries e ON e.tenant_id = i.tenant_id AND e.id = i.journal_entry_id
   WHERE i.status IN ('posted', 'cancelled')
  UNION ALL
  SELECT 'supplier_invoice', i.id, i.number, i.company_id, 'input', e.entry_date, -1, t.tax_code_id, t.code, t.rate, t.base, t.amount
    FROM supplier_invoice_line_taxes t JOIN supplier_invoices i ON i.tenant_id = t.tenant_id AND i.id = t.invoice_id
    JOIN journal_entries e ON e.tenant_id = i.tenant_id AND e.id = i.cancel_entry_id
   WHERE i.status = 'cancelled'";

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReportParams {
    /// First date counted (inclusive); default no lower bound.
    pub from: Option<NaiveDate>,
    /// Last date counted (inclusive); default no upper bound.
    pub to: Option<NaiveDate>,
    pub company_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TaxSummaryRow {
    /// `None` for an ad-hoc rate (an old per-line rate with no code).
    pub tax_code_id: Option<Uuid>,
    /// The code at the time of the document; `Ad-hoc` for an ad-hoc rate.
    pub code: String,
    /// `output` or `input`.
    pub kind: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rate: Decimal,
    /// Amount the tax was charged on.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TaxSummary {
    pub rows: Vec<TaxSummaryRow>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub output_tax: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub input_tax: Decimal,
    /// Output minus input: positive is owed, negative is recoverable.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub net_payable: Decimal,
}

pub async fn summary(c: &mut PgConnection, p: &ReportParams) -> Result<TaxSummary, ApiError> {
    let rows: Vec<TaxSummaryRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT tax_code_id, COALESCE(code, 'Ad-hoc') AS code, kind, rate, sum(sign * base) AS base, sum(sign * amount) AS tax
           FROM ({SOURCE}) s
          WHERE ($1::date IS NULL OR d >= $1) AND ($2::date IS NULL OR d <= $2) AND ($3::uuid IS NULL OR company_id = $3)
          GROUP BY tax_code_id, code, kind, rate ORDER BY kind, code, rate"
    )))
    .bind(p.from)
    .bind(p.to)
    .bind(p.company_id)
    .fetch_all(&mut *c)
    .await?;
    let sum = |k: &str| {
        rows.iter()
            .filter(|r| r.kind == k)
            .map(|r| r.tax)
            .sum::<Decimal>()
    };
    let (output_tax, input_tax) = (sum("output"), sum("input"));
    Ok(TaxSummary {
        rows,
        output_tax,
        input_tax,
        net_payable: output_tax - input_tax,
    })
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DocumentParams {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub company_id: Option<Uuid>,
    /// Only this code. Without it (and without `adhoc`) every code.
    pub tax_code_id: Option<Uuid>,
    /// Only ad-hoc rates.
    pub adhoc: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TaxDocumentRow {
    /// `customer_invoice` or `supplier_invoice`.
    pub doc_type: String,
    pub doc_id: Uuid,
    pub number: String,
    /// Date of the entry that counts it.
    pub date: NaiveDate,
    /// 1 for the document, -1 for its reversal.
    pub sign: i32,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax: Decimal,
}

/// The documents behind a summary line, for the drill-down.
pub async fn documents(
    c: &mut PgConnection,
    p: &DocumentParams,
) -> Result<Vec<TaxDocumentRow>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT doc_type, doc_id, number, d AS date, sign, sum(sign * base) AS base, sum(sign * amount) AS tax
           FROM ({SOURCE}) s
          WHERE ($1::date IS NULL OR d >= $1) AND ($2::date IS NULL OR d <= $2) AND ($3::uuid IS NULL OR company_id = $3)
            AND ($4::uuid IS NULL OR tax_code_id = $4) AND (NOT COALESCE($5, false) OR tax_code_id IS NULL)
          GROUP BY doc_type, doc_id, number, d, sign ORDER BY d DESC, number LIMIT 500"
    )))
    .bind(p.from)
    .bind(p.to)
    .bind(p.company_id)
    .bind(p.tax_code_id)
    .bind(p.adhoc)
    .fetch_all(&mut *c)
    .await?)
}
