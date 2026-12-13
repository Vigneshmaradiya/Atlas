//! Sales foundation (ADR 0032): quotations, sales orders and deliveries. Stock leaves only through
//! `atlas_inventory::post`; there is no pricing engine, tax, invoicing or ledger posting here.
use atlas_errors::ApiError;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub mod deliveries;
pub mod orders;
pub mod quotations;

pub(crate) const MAX_LINES: usize = 200;

pub(crate) fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

/// One line on a quotation or an order. Quantity is in the product's own unit.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SalesLineInput {
    pub product_id: Uuid,
    /// Greater than 0, at most 4 decimal places, as a string.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "2")]
    pub quantity: Decimal,
    /// 0 or more, at most 4 decimal places, as a string.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "9.99")]
    pub unit_price: Decimal,
    /// An output tax code (ADR 0043). With neither code nor group, the product's default output code applies.
    pub tax_code_id: Option<Uuid>,
    /// An output tax group instead of a code.
    pub tax_group_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SalesLine {
    pub id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    /// Rounded to 2 places per line.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub line_total: Decimal,
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
    /// The entered price contains the tax: the line total is gross.
    pub tax_inclusive: bool,
    /// Tax of the line, computed in Rust; 0 for an exempt customer.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_amount: Decimal,
    /// Always 0 on a quotation.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub delivered_quantity: Decimal,
}

/// Filters and paging shared by the three lists.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Matches the number or the customer name (case-insensitive).
    pub q: Option<String>,
    /// A status of the document; unknown values are refused; deliveries have no status filter.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

impl ListParams {
    /// (search pattern, limit, offset), refusing a status outside `allowed`.
    pub(crate) fn args(&self, allowed: &[&str]) -> Result<(Option<String>, i64, i64), ApiError> {
        let (limit, offset) = (self.limit.unwrap_or(25), self.offset.unwrap_or(0));
        if !(1..=200).contains(&limit) || offset < 0 {
            return Err(bad("limit must be 1-200 and offset 0 or more"));
        }
        if self
            .status
            .as_deref()
            .is_some_and(|s| !allowed.contains(&s))
        {
            return Err(bad("unknown status"));
        }
        Ok((
            atlas_errors::validate::like_pattern(self.q.as_deref()),
            limit,
            offset,
        ))
    }
}

pub(crate) fn validate_lines(lines: &[SalesLineInput]) -> Result<(), ApiError> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(bad(format!("needs 1-{MAX_LINES} lines")));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut seen = std::collections::HashSet::new();
    for (i, l) in lines.iter().enumerate() {
        let n = i + 1;
        if l.quantity <= Decimal::ZERO || l.quantity >= limit {
            return Err(bad(format!("line {n}: quantity must be greater than 0")));
        }
        if l.unit_price < Decimal::ZERO || l.unit_price >= limit {
            return Err(bad(format!("line {n}: unit price must be 0 or more")));
        }
        if l.quantity.normalize().scale() > 4 || l.unit_price.normalize().scale() > 4 {
            return Err(bad(format!("line {n}: at most 4 decimal places")));
        }
        if !seen.insert(l.product_id) {
            return Err(bad(format!("line {n}: product appears twice")));
        }
    }
    Ok(())
}

/// Currency (None: the company's base currency, see [`resolve_currency`]) and trimmed notes.
pub(crate) fn clean_header(
    currency: Option<&str>,
    notes: Option<&str>,
) -> Result<(Option<String>, Option<String>), ApiError> {
    let currency = currency.map(|c| c.trim().to_uppercase());
    if currency
        .as_ref()
        .is_some_and(|c| c.len() != 3 || !c.chars().all(|c| c.is_ascii_uppercase()))
    {
        return Err(bad("currency must be a 3-letter code"));
    }
    let notes = notes
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if notes.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(bad("notes must be at most 1000 characters"));
    }
    Ok((currency, notes))
}

/// The document's currency (default: the company's base) and its frozen rate to the base currency (ADR 0057). On an edit, `keep`
/// is the stored (currency, rate): they stay unless the currency changed or a rate was typed.
pub(crate) async fn resolve_currency(
    c: &mut PgConnection,
    company: Uuid,
    currency: Option<String>,
    explicit: Option<Decimal>,
    keep: Option<(String, Decimal)>,
) -> Result<(String, Decimal), ApiError> {
    let currency = match currency {
        Some(cur) => cur,
        None => atlas_currency::base_currency(c, company).await?,
    };
    if let Some((cur, rate)) = keep {
        if cur == currency && explicit.is_none() {
            return Ok((cur, rate));
        }
    }
    let rate = atlas_currency::document_rate(
        c,
        company,
        &currency,
        chrono::Utc::now().date_naive(),
        explicit,
    )
    .await?;
    Ok((currency, rate))
}

/// The customer, warehouse and products must exist (RLS hides other tenants') and be active. Returns the warehouse's company.
pub(crate) async fn check_refs(
    c: &mut PgConnection,
    customer_id: Uuid,
    warehouse_id: Uuid,
    lines: &[SalesLineInput],
) -> Result<Uuid, ApiError> {
    let customer: Option<bool> = sqlx::query_scalar("SELECT active FROM customers WHERE id = $1")
        .bind(customer_id)
        .fetch_optional(&mut *c)
        .await?;
    match customer {
        None => return Err(bad("customer does not exist")),
        Some(false) => return Err(bad("customer is inactive")),
        Some(true) => {}
    }
    let wh: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT company_id, active FROM warehouses WHERE id = $1")
            .bind(warehouse_id)
            .fetch_optional(&mut *c)
            .await?;
    let company = match wh {
        None => return Err(bad("warehouse does not exist")),
        Some((_, false)) => return Err(bad("warehouse is inactive")),
        Some((company, true)) => company,
    };
    let ids: Vec<Uuid> = lines.iter().map(|l| l.product_id).collect();
    let ok: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE id = ANY($1) AND active")
        .bind(&ids)
        .fetch_one(&mut *c)
        .await?;
    if ok as usize != ids.len() {
        return Err(bad("one or more products do not exist or are inactive"));
    }
    Ok(company)
}

/// `table` and `parent` come from the callers' constants, never from a request.
pub(crate) async fn insert_lines(
    c: &mut PgConnection,
    table: &'static str,
    parent: &'static str,
    id: Uuid,
    customer_id: Uuid,
    lines: &[SalesLineInput],
) -> Result<(), ApiError> {
    // Tax is computed in Rust for the whole document (ADR 0043).
    let ins: Vec<atlas_tax::LineIn> = lines
        .iter()
        .map(|l| atlas_tax::LineIn {
            product_id: l.product_id,
            amount: atlas_tax::r2(l.quantity * l.unit_price),
            sel: atlas_tax::Selection {
                tax_code_id: l.tax_code_id,
                tax_group_id: l.tax_group_id,
                tax_rate: None,
            },
        })
        .collect();
    let taxes = atlas_tax::compute_lines(
        c,
        atlas_tax::Side::Output,
        customer_id,
        chrono::Utc::now().date_naive(),
        &ins,
        true,
    )
    .await?;
    let sql = format!(
        "INSERT INTO {table} (tenant_id, {parent}, line_no, product_id, quantity, unit_price, tax_code_id, tax_group_id, tax_inclusive, tax_amount)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9)"
    );
    for (i, l) in lines.iter().enumerate() {
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(id)
            .bind(i as i32 + 1)
            .bind(l.product_id)
            .bind(l.quantity)
            .bind(l.unit_price)
            .bind(taxes[i].tax_code_id)
            .bind(taxes[i].tax_group_id)
            .bind(taxes[i].inclusive)
            .bind(taxes[i].tax)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}
