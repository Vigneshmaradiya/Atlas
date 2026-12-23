//! Procurement: purchase orders. Callers pass a connection already inside a tenant transaction
//! (`atlas_database::begin_tenant`), so RLS scopes every query. Status moves and frozen lines are
//! also enforced by database triggers; the checks here give callers a proper error first.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub mod approvals;
pub mod requisitions;

const MAX_LINES: usize = 200;

// Quantities and prices travel as JSON strings ("12.5000"), never floats.
#[derive(Debug, Deserialize, ToSchema)]
pub struct NewLine {
    pub product_id: Uuid,
    /// Greater than 0, at most 4 decimal places. A string, e.g. `"12.5"`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12.5")]
    pub quantity: Decimal,
    /// 0 or more, at most 4 decimal places, in the order's currency.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "99.95")]
    pub unit_price: Decimal,
    /// Tax percent, 0-100 with at most 2 decimals, e.g. `"18"`. Default 0.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "18")]
    pub tax_rate: Option<Decimal>,
    /// An input tax code (ADR 0020) instead of `tax_rate`. With neither, the product's default input code applies.
    pub tax_code_id: Option<Uuid>,
    /// An input tax group instead of a code or a rate.
    pub tax_group_id: Option<Uuid>,
    /// The unit the line is ordered in. Default: the product's own unit. Another unit needs a
    /// conversion to the product's unit (master data); stock is always counted in the product's unit.
    pub unit_id: Option<Uuid>,
    /// Values of the line's custom fields (ADR 0009); a required field must be given.
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The editable content of a purchase order (used to create it and to replace a draft's content).
#[derive(Debug, Deserialize, ToSchema)]
pub struct PurchaseOrderInput {
    pub supplier_id: Uuid,
    /// The order's company is the warehouse's company.
    pub warehouse_id: Uuid,
    /// ISO currency code from the catalogue; default is the company's base currency.
    pub currency: Option<String>,
    /// 1 unit of the order currency in base-currency units (ADR 0030). Default: the stored rate on or before today. Draft only.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    /// When delivery is expected. Not before the order date (422), so a date that has already passed cannot be entered
    /// for an order dated today.
    pub expected_date: Option<NaiveDate>,
    /// The date of the order (ADR 0038). Default: today. Not in the future (422). On an edit, leave it out to keep the stored date.
    #[serde(default)]
    pub order_date: Option<NaiveDate>,
    pub notes: Option<String>,
    /// Custom field values by key (ADR 0009), validated against the tenant's `purchase_order` definitions. On an edit they
    /// merge key by key and `null` removes a value; only a draft can change them.
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
    /// 1-200 lines, one per product.
    pub lines: Vec<NewLine>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Line {
    pub id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    /// The unit this line is ordered in.
    pub unit_id: Uuid,
    pub unit_code: String,
    /// The product's own (stock) unit.
    pub base_unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    /// 1 line unit = `uom_factor` base units, copied when the line was written.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub uom_factor: Decimal,
    /// `quantity x uom_factor`, in the product's unit.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub line_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_amount: Decimal,
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
    /// In the product's unit (compare with `base_quantity`).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub received_quantity: Decimal,
    /// Custom field values (ADR 0009), keyed by field key.
    #[schema(value_type = std::collections::HashMap<String, serde_json::Value>)]
    pub extensions: serde_json::Value,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Summary {
    pub id: Uuid,
    pub number: String,
    /// draft, approved, partially_received, received or cancelled.
    pub status: String,
    pub currency: String,
    /// The company's base currency and the order's rate to it (1 order-currency unit in base units), ADR 0030.
    pub base_currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub exchange_rate: Decimal,
    pub company_name: String,
    pub supplier_name: String,
    pub warehouse_code: String,
    pub order_date: NaiveDate,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// `total * exchange_rate` in the base currency, rounded to its minor units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_total: Decimal,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Header {
    pub id: Uuid,
    pub number: String,
    pub status: String,
    pub currency: String,
    pub base_currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub exchange_rate: Decimal,
    pub company_id: Uuid,
    pub company_name: String,
    pub supplier_id: Uuid,
    pub supplier_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub order_date: NaiveDate,
    pub expected_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub created_by: Uuid,
    pub approved_by: Option<Uuid>,
    /// Custom field values by key (ADR 0009); definitions come from `GET /custom-fields?entity=purchase_order`.
    #[schema(value_type = std::collections::HashMap<String, serde_json::Value>)]
    pub extensions: serde_json::Value,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PurchaseOrder {
    #[serde(flatten)]
    pub header: Header,
    pub lines: Vec<Line>,
    /// Sum of line totals, before tax.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub subtotal: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub tax_total: Decimal,
    /// `subtotal + tax_total`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// `total * exchange_rate` in the company's base currency, rounded to its minor units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_total: Decimal,
}

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::Validation(msg.into())
}

/// Checks the shape of the input; existence/activeness of referenced records is checked in the DB.
fn validate(input: &PurchaseOrderInput) -> Result<(Option<String>, Option<String>), ApiError> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(bad(format!("an order needs 1-{MAX_LINES} lines")));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut seen = std::collections::HashSet::new();
    for (i, l) in input.lines.iter().enumerate() {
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
        if let Some(t) = l.tax_rate {
            if t < Decimal::ZERO || t > Decimal::from(100) || t.normalize().scale() > 2 {
                return Err(bad(format!(
                    "line {n}: tax rate must be 0-100 with at most 2 decimals"
                )));
            }
        }
        if !seen.insert(l.product_id) {
            return Err(bad(format!("line {n}: product appears twice")));
        }
    }
    let currency = input.currency.as_deref().map(|c| c.trim().to_uppercase());
    if currency
        .as_ref()
        .is_some_and(|c| c.len() != 3 || !c.chars().all(|c| c.is_ascii_uppercase()))
    {
        return Err(bad("currency must be a 3-letter code"));
    }
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if notes.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(bad("notes must be at most 1000 characters"));
    }
    Ok((currency, notes))
}

pub use atlas_inventory::next_number;

/// Verifies the referenced supplier, warehouse and products exist (RLS hides other tenants') and are
/// active; returns the warehouse's company.
/// The order date an order gets and the rule that an expected delivery is not before it. The database enforces the same
/// (`CHECK (expected_date >= order_date)`, migration 0009); checking here turns a violation into a 422 instead of a 500.
/// "Today" is the database's `current_date`, the same clock as the column default.
async fn check_dates(
    c: &mut PgConnection,
    input: &PurchaseOrderInput,
    stored: Option<NaiveDate>,
) -> Result<NaiveDate, ApiError> {
    let today: NaiveDate = sqlx::query_scalar("SELECT current_date")
        .fetch_one(&mut *c)
        .await?;
    let order_date = input.order_date.or(stored).unwrap_or(today);
    if order_date > today {
        return Err(bad("the order date cannot be in the future"));
    }
    if input.expected_date.is_some_and(|e| e < order_date) {
        return Err(bad(format!(
            "the expected delivery date cannot be before the order date ({order_date})"
        )));
    }
    Ok(order_date)
}

async fn check_references(
    c: &mut PgConnection,
    input: &PurchaseOrderInput,
) -> Result<Uuid, ApiError> {
    let supplier: Option<bool> = sqlx::query_scalar("SELECT active FROM suppliers WHERE id = $1")
        .bind(input.supplier_id)
        .fetch_optional(&mut *c)
        .await?;
    match supplier {
        None => return Err(bad("supplier does not exist")),
        Some(false) => return Err(bad("supplier is inactive")),
        Some(true) => {}
    }
    let wh: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT company_id, active FROM warehouses WHERE id = $1")
            .bind(input.warehouse_id)
            .fetch_optional(&mut *c)
            .await?;
    let company = match wh {
        None => return Err(bad("warehouse does not exist")),
        Some((_, false)) => return Err(bad("warehouse is inactive")),
        Some((company, true)) => company,
    };
    let ids: Vec<Uuid> = input.lines.iter().map(|l| l.product_id).collect();
    let ok: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE id = ANY($1) AND active")
        .bind(&ids)
        .fetch_one(&mut *c)
        .await?;
    if ok as usize != ids.len() {
        return Err(bad("one or more products do not exist or are inactive"));
    }
    Ok(company)
}

/// A line with its unit resolved: `base_quantity = quantity x factor` is in the product's unit.
struct Resolved<'a> {
    line: &'a NewLine,
    unit_id: Uuid,
    factor: Decimal,
    base_quantity: Decimal,
}

/// Works out each line's unit and factor. A line in another unit than the product's needs an explicit
/// conversion (direct pair only); the factor is copied onto the line so later edits to the conversion
/// never rewrite existing orders.
async fn resolve_units<'a>(
    c: &mut PgConnection,
    lines: &'a [NewLine],
) -> Result<Vec<Resolved<'a>>, ApiError> {
    let mut out = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        let base: Uuid = sqlx::query_scalar("SELECT uom_id FROM products WHERE id = $1")
            .bind(l.product_id)
            .fetch_one(&mut *c)
            .await?;
        let unit_id = l.unit_id.unwrap_or(base);
        let factor = if unit_id == base {
            Decimal::ONE
        } else {
            sqlx::query_scalar(
                "SELECT factor FROM unit_conversions WHERE from_uom_id = $1 AND to_uom_id = $2",
            )
            .bind(unit_id)
            .bind(base)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| {
                bad(format!(
                    "line {}: no conversion from that unit to the product's unit",
                    i + 1
                ))
            })?
        };
        let base_quantity = l.quantity * factor;
        if base_quantity.normalize().scale() > 4
            || base_quantity >= Decimal::from(1_000_000_000_000_i64)
        {
            return Err(bad(format!(
                "line {}: quantity in the product's unit must have at most 4 decimals",
                i + 1
            )));
        }
        out.push(Resolved {
            line: l,
            unit_id,
            factor,
            base_quantity,
        });
    }
    Ok(out)
}

async fn insert_lines(
    c: &mut PgConnection,
    po: Uuid,
    supplier: Uuid,
    lines: &[NewLine],
) -> Result<(), ApiError> {
    // Tax is computed in Rust for the whole order (ADR 0020); purchase prices are never tax-inclusive.
    let ins: Vec<atlas_tax::LineIn> = lines
        .iter()
        .map(|l| atlas_tax::LineIn {
            product_id: l.product_id,
            amount: atlas_tax::r2(l.quantity * l.unit_price),
            sel: atlas_tax::Selection {
                tax_code_id: l.tax_code_id,
                tax_group_id: l.tax_group_id,
                tax_rate: l.tax_rate,
            },
        })
        .collect();
    let taxes = atlas_tax::compute_lines(
        c,
        atlas_tax::Side::Input,
        supplier,
        chrono::Utc::now().date_naive(),
        &ins,
        false,
    )
    .await?;
    for (i, r) in resolve_units(c, lines).await?.into_iter().enumerate() {
        // A draft's lines are rewritten whole, so each line's values are validated as a new record (required fields apply).
        let given = r.line.extensions.clone().unwrap_or_default();
        let extensions = atlas_master_data::custom_fields::merge_extensions(
            c,
            "purchase_order_line",
            &given,
            None,
        )
        .await
        .map_err(|e| match e {
            ApiError::Validation(m) => bad(format!("line {}: {m}", i + 1)),
            other => other,
        })?;
        sqlx::query(
            "INSERT INTO purchase_order_lines
               (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, tax_rate, uom_id, uom_factor, base_quantity, extensions,
                tax_code_id, tax_group_id, tax_amount)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(po)
        .bind(i as i32 + 1)
        .bind(r.line.product_id)
        .bind(r.line.quantity)
        .bind(r.line.unit_price)
        .bind(r.line.tax_rate.unwrap_or_default())
        .bind(r.unit_id)
        .bind(r.factor)
        .bind(r.base_quantity)
        .bind(&extensions)
        .bind(taxes[i].tax_code_id)
        .bind(taxes[i].tax_group_id)
        .bind(taxes[i].tax)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// The order's currency (default: the company's base) and its frozen rate to the base currency (ADR 0030). On an edit, `keep` is
/// the stored (currency, rate): they stay unless the currency changed or a rate was typed.
async fn resolve_currency(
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

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: PurchaseOrderInput,
) -> Result<PurchaseOrder, ApiError> {
    let (currency, notes) = validate(&input)?;
    let company = check_references(c, &input).await?;
    let order_date = check_dates(c, &input, None).await?;
    let (currency, rate) =
        resolve_currency(c, company, currency, input.exchange_rate, None).await?;
    let number = next_number(c, company, "purchase_order", "PO").await?;
    let given = input.extensions.clone().unwrap_or_default();
    let extensions =
        atlas_master_data::custom_fields::merge_extensions(c, "purchase_order", &given, None)
            .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO purchase_orders (tenant_id, number, company_id, supplier_id, warehouse_id, currency, expected_date, notes, created_by, extensions, exchange_rate, order_date)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.supplier_id)
    .bind(input.warehouse_id)
    .bind(&currency)
    .bind(input.expected_date)
    .bind(&notes)
    .bind(actor.user_id)
    .bind(&extensions)
    .bind(rate)
    .bind(order_date)
    .fetch_one(&mut *c)
    .await?;
    insert_lines(c, id, input.supplier_id, &input.lines).await?;
    actor
        .record(
            c,
            "purchase_order.created",
            "purchase_order",
            id,
            serde_json::json!({ "number": number, "lines": input.lines.len(), "extensions": given }),
        )
        .await?;
    approvals::notify_deciders(c, id).await?;
    get(c, id).await
}

macro_rules! header_select {
    () => {
        "SELECT po.id, po.number, po.status, po.currency, co.base_currency, po.exchange_rate, po.company_id, co.name AS company_name, po.supplier_id, s.name AS supplier_name,
                po.warehouse_id, w.code AS warehouse_code, po.order_date, po.expected_date, po.notes,
                po.created_by, po.approved_by, po.extensions
         FROM purchase_orders po
         JOIN companies co ON co.tenant_id = po.tenant_id AND co.id = po.company_id
         JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
         JOIN warehouses w ON w.tenant_id = po.tenant_id AND w.id = po.warehouse_id"
    };
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<PurchaseOrder, ApiError> {
    let header: Header = sqlx::query_as(concat!(header_select!(), " WHERE po.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("purchase order"))?;
    let lines: Vec<Line> = sqlx::query_as(
        "SELECT l.id, l.line_no, l.product_id, p.sku, p.name AS product_name,
                l.uom_id AS unit_id, u.code AS unit_code, bu.code AS base_unit_code,
                l.quantity, l.uom_factor, l.base_quantity, l.unit_price, l.line_total,
                l.tax_rate, l.tax_amount, l.tax_code_id, l.tax_group_id, l.received_quantity, l.extensions
         FROM purchase_order_lines l
         JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
         JOIN units_of_measure u ON u.tenant_id = l.tenant_id AND u.id = l.uom_id
         JOIN units_of_measure bu ON bu.tenant_id = p.tenant_id AND bu.id = p.uom_id
         WHERE l.purchase_order_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let subtotal: Decimal = lines.iter().map(|l| l.line_total).sum();
    let tax_total: Decimal = lines.iter().map(|l| l.tax_amount).sum();
    let base_total = atlas_currency::to_base(
        subtotal + tax_total,
        header.exchange_rate,
        atlas_currency::minor_units(c, &header.base_currency).await?,
    );
    Ok(PurchaseOrder {
        header,
        lines,
        subtotal,
        tax_total,
        total: subtotal + tax_total,
        base_total,
    })
}

/// Filters and paging for `list`. `q` matches the number or the supplier name (case-insensitive).
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    pub q: Option<String>,
    /// draft, approved, partially_received, received or cancelled.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
    /// number, date, company, supplier, status or total. Default: newest first.
    pub sort: Option<String>,
    /// asc or desc (default desc for the default order, asc once `sort` is given).
    pub dir: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SummaryPage {
    pub items: Vec<Summary>,
    /// All orders matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// Orders per status for the status tabs.
#[derive(Debug, Serialize, ToSchema)]
pub struct StatusCount {
    pub status: String,
    pub count: i64,
}

/// Counts per status for the search text `q` (number or supplier name), ignoring any status filter,
/// so the tabs always show the whole picture. Statuses with no orders are left out.
pub async fn status_counts(
    c: &mut PgConnection,
    q: Option<&str>,
) -> Result<Vec<StatusCount>, ApiError> {
    let pattern = atlas_errors::validate::like_pattern(q);
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT po.status, count(*)
         FROM purchase_orders po
         JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
         WHERE ($1::text IS NULL OR po.number ILIKE $1 OR s.name ILIKE $1)
         GROUP BY po.status ORDER BY po.status",
    )
    .bind(&pattern)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(status, count)| StatusCount { status, count })
        .collect())
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<SummaryPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if let Some(st) = p.status.as_deref() {
        if ![
            "draft",
            "approved",
            "partially_received",
            "received",
            "cancelled",
        ]
        .contains(&st)
        {
            return Err(bad("unknown status"));
        }
    }
    // The ORDER BY comes from this closed list, never from the request text.
    let direction = match p.dir.as_deref() {
        None | Some("asc") => "ASC",
        Some("desc") => "DESC",
        Some(_) => return Err(bad("dir must be asc or desc")),
    };
    let order = match p.sort.as_deref() {
        None => "po.created_at DESC".to_string(),
        Some("number") => format!("po.number {direction}"),
        Some("date") => format!("po.order_date {direction}"),
        Some("company") => format!("company_name {direction}"),
        Some("supplier") => format!("supplier_name {direction}"),
        Some("status") => format!("po.status {direction}"),
        Some("total") => format!("t.total {direction}"),
        Some(_) => return Err(bad("unknown sort column")),
    };
    let pattern = atlas_errors::validate::like_pattern(p.q.as_deref());
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM purchase_orders po
         JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
         WHERE ($1::text IS NULL OR po.number ILIKE $1 OR s.name ILIKE $1)
           AND ($2::text IS NULL OR po.status = $2)",
    )
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let sql = format!(
        "SELECT po.id, po.number, po.status, po.currency, co.base_currency, po.exchange_rate, co.name AS company_name, s.name AS supplier_name,
                w.code AS warehouse_code, po.order_date, t.total, round(t.total * po.exchange_rate, bc.minor_units) AS base_total
         FROM purchase_orders po
         JOIN companies co ON co.tenant_id = po.tenant_id AND co.id = po.company_id
         JOIN currencies bc ON bc.code = co.base_currency
         CROSS JOIN LATERAL (SELECT COALESCE(sum(l.line_total + l.tax_amount), 0) AS total FROM purchase_order_lines l WHERE l.purchase_order_id = po.id) t
         JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
         JOIN warehouses w ON w.tenant_id = po.tenant_id AND w.id = po.warehouse_id
         WHERE ($1::text IS NULL OR po.number ILIKE $1 OR s.name ILIKE $1)
           AND ($2::text IS NULL OR po.status = $2)
         ORDER BY {order}, po.created_at DESC, po.number DESC LIMIT $3 OFFSET $4"
    );
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&pattern)
        .bind(&p.status)
        .bind(limit)
        .bind(offset)
        .fetch_all(c)
        .await?;
    Ok(SummaryPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Locks the order row (so edits and status moves on one order queue up) and returns its status.
async fn lock_status(c: &mut PgConnection, id: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("purchase order"))
}

/// Replaces a draft's content (header fields and all lines).
pub async fn update_draft(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: PurchaseOrderInput,
) -> Result<PurchaseOrder, ApiError> {
    let (currency, notes) = validate(&input)?;
    let status = lock_status(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be edited"
        )));
    }
    // Judged before the update below: the edit itself moves `updated_at`, which ends the "sent back" state.
    let was_sent_back = approvals::is_sent_back(c, id).await?;
    let company = check_references(c, &input).await?;
    let stored: (String, Decimal, NaiveDate) = sqlx::query_as(
        "SELECT currency, exchange_rate, order_date FROM purchase_orders WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let order_date = check_dates(c, &input, Some(stored.2)).await?;
    let stored = (stored.0, stored.1);
    let (currency, rate) =
        resolve_currency(c, company, currency, input.exchange_rate, Some(stored)).await?;
    let given = input.extensions.clone().unwrap_or_default();
    let current: serde_json::Value =
        sqlx::query_scalar("SELECT extensions FROM purchase_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let extensions = atlas_master_data::custom_fields::merge_extensions(
        c,
        "purchase_order",
        &given,
        Some(&current),
    )
    .await?;
    atlas_master_data::custom_fields::check_required(c, "purchase_order", &extensions).await?;
    sqlx::query(
        "UPDATE purchase_orders SET company_id = $2, supplier_id = $3, warehouse_id = $4, currency = $5,
                expected_date = $6, notes = $7, extensions = $8, exchange_rate = $9, order_date = $10, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(company)
    .bind(input.supplier_id)
    .bind(input.warehouse_id)
    .bind(&currency)
    .bind(input.expected_date)
    .bind(&notes)
    .bind(&extensions)
    .bind(rate)
    .bind(order_date)
    .execute(&mut *c)
    .await?;
    sqlx::query("DELETE FROM purchase_order_lines WHERE purchase_order_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    insert_lines(c, id, input.supplier_id, &input.lines).await?;
    approvals::clear_decisions(c, actor, id).await?;
    actor
        .record(
            c,
            "purchase_order.updated",
            "purchase_order",
            id,
            serde_json::json!({ "lines": input.lines.len(), "extensions": given }),
        )
        .await?;
    // An edit puts a sent-back draft back in the inbox: tell the approvers again.
    if was_sent_back {
        approvals::notify_deciders(c, id).await?;
    }
    get(c, id).await
}

/// draft -> approved through the tenant's approval policy: records one decision, approves after the last step.
pub use approvals::decide as approve;

/// draft or approved (nothing received yet) -> cancelled.
pub async fn cancel(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<PurchaseOrder, ApiError> {
    let status = lock_status(c, id).await?;
    if status != "draft" && status != "approved" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be cancelled"
        )));
    }
    let received: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_order_lines WHERE purchase_order_id = $1 AND received_quantity > 0",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if received > 0 {
        return Err(ApiError::Conflict(
            "goods were already received; the order cannot be cancelled".into(),
        ));
    }
    sqlx::query(
        "UPDATE purchase_orders SET status = 'cancelled', updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "purchase_order.cancelled",
            "purchase_order",
            id,
            serde_json::json!({ "from": status }),
        )
        .await?;
    // A requisition converted into this order goes back to approved, so the need is not lost.
    requisitions::reopen_for_order(c, actor, id).await?;
    get(c, id).await
}

// ---- Goods receipts -------------------------------------------------------------------------

/// One line of a delivery: how much of a purchase order line arrived, in the product's own unit.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ReceiptLineInput {
    pub purchase_order_line_id: Uuid,
    /// Greater than 0, at most 4 decimals, in the product's unit (see the order line's `base_unit_code`).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "60")]
    pub quantity: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReceiptInput {
    /// The day the goods arrived (ADR 0038). Default: today. Not in the future and not before the order date (422); the
    /// stock movements and the journal entry of the receipt are dated that day, so its fiscal period must be open (409).
    #[serde(default)]
    pub received_on: Option<NaiveDate>,
    pub notes: Option<String>,
    /// 1-200 lines, one per purchase order line. A partial delivery lists only what arrived.
    pub lines: Vec<ReceiptLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ReceiptLine {
    pub id: Uuid,
    pub purchase_order_line_id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ReceiptHeader {
    pub id: Uuid,
    pub number: String,
    pub purchase_order_id: Uuid,
    pub po_number: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub notes: Option<String>,
    pub received_by: Uuid,
    pub received_at: chrono::DateTime<chrono::Utc>,
    /// Set once the receipt has been reversed; its stock was taken back by counter-movements.
    pub reversed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub reversal_reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GoodsReceipt {
    #[serde(flatten)]
    pub header: ReceiptHeader,
    pub lines: Vec<ReceiptLine>,
}

/// Whether `receive` did the work or recognised a retry of work already done.
#[derive(Debug)]
pub enum Received {
    Created(GoodsReceipt),
    Replayed(GoodsReceipt),
}

const RECEIPT_SCOPE: &str = "goods_receipt";

fn check_key(key: &str) -> Result<(), ApiError> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "_.:-".contains(ch))
    {
        return Err(bad(
            "Idempotency-Key must be 1-64 characters: letters, digits, _ . : -",
        ));
    }
    Ok(())
}

pub async fn get_receipt(c: &mut PgConnection, id: Uuid) -> Result<GoodsReceipt, ApiError> {
    let header: ReceiptHeader = sqlx::query_as(
        "SELECT g.id, g.number, g.purchase_order_id, po.number AS po_number, g.warehouse_id,
                w.code AS warehouse_code, g.notes, g.received_by, g.received_at,
                rv.reversed_at, rv.reason AS reversal_reason
         FROM goods_receipts g
         LEFT JOIN goods_receipt_reversals rv ON rv.tenant_id = g.tenant_id AND rv.goods_receipt_id = g.id
         JOIN purchase_orders po ON po.tenant_id = g.tenant_id AND po.id = g.purchase_order_id
         JOIN warehouses w ON w.tenant_id = g.tenant_id AND w.id = g.warehouse_id
         WHERE g.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("goods receipt"))?;
    let lines = sqlx::query_as(
        "SELECT r.id, r.purchase_order_line_id, l.line_no, r.product_id, p.sku, p.name AS product_name,
                u.code AS unit_code, r.quantity
         FROM goods_receipt_lines r
         JOIN purchase_order_lines l ON l.tenant_id = r.tenant_id AND l.id = r.purchase_order_line_id
         JOIN products p ON p.tenant_id = r.tenant_id AND p.id = r.product_id
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         WHERE r.goods_receipt_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(GoodsReceipt { header, lines })
}

/// Receipts of one purchase order, newest first.
pub async fn list_receipts(
    c: &mut PgConnection,
    purchase_order_id: Uuid,
) -> Result<Vec<GoodsReceipt>, ApiError> {
    lock_status_readonly(c, purchase_order_id).await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM goods_receipts WHERE purchase_order_id = $1 ORDER BY received_at DESC, number DESC",
    )
    .bind(purchase_order_id)
    .fetch_all(&mut *c)
    .await?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(get_receipt(c, id).await?);
    }
    Ok(out)
}

async fn lock_status_readonly(c: &mut PgConnection, id: Uuid) -> Result<(), ApiError> {
    sqlx::query_scalar::<_, String>("SELECT status FROM purchase_orders WHERE id = $1")
        .bind(id)
        .fetch_optional(c)
        .await?
        .map(|_| ())
        .ok_or(ApiError::NotFound("purchase order"))
}

/// Receives goods against an approved (or partially received) purchase order, in ONE transaction:
/// claim the idempotency key, lock the order and its lines, check quantities, write the receipt,
/// append stock movements and update balances, advance the order's received quantities and status,
/// then audit and enqueue the outbox event. If anything fails, nothing is kept (including the key),
/// so the caller may retry. Repeating a finished request returns the original receipt.
pub async fn receive(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    purchase_order_id: Uuid,
    key: &str,
    input: ReceiptInput,
) -> Result<Received, ApiError> {
    check_key(key)?;
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(bad(format!("a receipt needs 1-{MAX_LINES} lines")));
    }
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if notes.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(bad("notes must be at most 1000 characters"));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, l) in input.lines.iter().enumerate() {
        if l.quantity <= Decimal::ZERO || l.quantity >= Decimal::from(1_000_000_000_000_i64) {
            return Err(bad(format!(
                "line {}: quantity must be greater than 0",
                i + 1
            )));
        }
        if l.quantity.normalize().scale() > 4 {
            return Err(bad(format!("line {}: at most 4 decimal places", i + 1)));
        }
        if !seen.insert(l.purchase_order_line_id) {
            return Err(bad(format!("line {}: order line appears twice", i + 1)));
        }
    }

    // Normalised so "60" and "60.0" are the same request; sorted so line order does not matter.
    let mut canon: Vec<(Uuid, String)> = input
        .lines
        .iter()
        .map(|l| (l.purchase_order_line_id, l.quantity.normalize().to_string()))
        .collect();
    canon.sort();
    let request = serde_json::json!({
        "purchase_order_id": purchase_order_id,
        "received_on": input.received_on,
        "notes": notes,
        "lines": canon.iter().map(|(id, q)| serde_json::json!({"line": id, "quantity": q})).collect::<Vec<_>>(),
    });
    let scope = format!("{RECEIPT_SCOPE}:{purchase_order_id}");
    if let atlas_reliability::Claim::Replay(id) =
        atlas_reliability::claim(c, &scope, key, &request).await?
    {
        return Ok(Received::Replayed(get_receipt(c, id).await?));
    }

    let status = lock_status(c, purchase_order_id).await?;
    if status != "approved" && status != "partially_received" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot receive goods"
        )));
    }
    let (warehouse_id, company_id, order_date): (Uuid, Uuid, NaiveDate) = sqlx::query_as(
        "SELECT warehouse_id, company_id, order_date FROM purchase_orders WHERE id = $1",
    )
    .bind(purchase_order_id)
    .fetch_one(&mut *c)
    .await?;
    let at = atlas_inventory::document_time(input.received_on, "the receipt date")?;
    if input.received_on.is_some_and(|d| d < order_date) {
        return Err(bad(format!(
            "the receipt date cannot be before the order date ({order_date})"
        )));
    }

    let ids: Vec<Uuid> = input
        .lines
        .iter()
        .map(|l| l.purchase_order_line_id)
        .collect();
    let rows: Vec<(Uuid, Uuid, i32, Decimal, Decimal, Decimal, Decimal)> = sqlx::query_as(
        "SELECT id, product_id, line_no, base_quantity, received_quantity, unit_price, quantity
         FROM purchase_order_lines WHERE purchase_order_id = $1 AND id = ANY($2) ORDER BY line_no FOR UPDATE",
    )
    .bind(purchase_order_id)
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() != ids.len() {
        return Err(bad("a line does not belong to this purchase order"));
    }
    for (id, _, line_no, base, got, ..) in &rows {
        let qty = input
            .lines
            .iter()
            .find(|l| l.purchase_order_line_id == *id)
            .map(|l| l.quantity)
            .unwrap_or_default();
        if qty > base - got {
            return Err(ApiError::Conflict(format!(
                "line {line_no}: only {} left to receive",
                (base - got).normalize()
            )));
        }
    }

    // Stock is valued in the company's base currency: the order's frozen rate turns its price into it (ADR 0030).
    let po_rate: Decimal =
        sqlx::query_scalar("SELECT exchange_rate FROM purchase_orders WHERE id = $1")
            .bind(purchase_order_id)
            .fetch_one(&mut *c)
            .await?;
    let number = next_number(c, company_id, "goods_receipt", "GR").await?;
    let receipt_id: Uuid = sqlx::query_scalar(
        "INSERT INTO goods_receipts (tenant_id, number, company_id, purchase_order_id, warehouse_id, notes, received_by, received_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $6, $2, $3, $4, $5, COALESCE($7, now())) RETURNING id",
    )
    .bind(&number)
    .bind(purchase_order_id)
    .bind(warehouse_id)
    .bind(&notes)
    .bind(actor.user_id)
    .bind(company_id)
    .bind(at)
    .fetch_one(&mut *c)
    .await?;
    for (line_id, product_id, _, base, _, price, ordered) in &rows {
        let qty = input
            .lines
            .iter()
            .find(|l| l.purchase_order_line_id == *line_id)
            .map(|l| l.quantity)
            .unwrap_or_default();
        sqlx::query(
            "INSERT INTO goods_receipt_lines (tenant_id, goods_receipt_id, purchase_order_line_id, product_id, quantity)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(receipt_id)
        .bind(line_id)
        .bind(product_id)
        .bind(qty)
        .execute(&mut *c)
        .await?;
        sqlx::query("UPDATE purchase_order_lines SET received_quantity = received_quantity + $2 WHERE id = $1")
            .bind(line_id)
            .bind(qty)
            .execute(&mut *c)
            .await?;
        // Stock is valued at the order price: price per order unit, converted to the base unit (ADR 0018).
        atlas_inventory::post_valued(
            c,
            &atlas_inventory::Posting {
                product_id: *product_id,
                warehouse_id,
                quantity: qty,
                movement_type: "receipt",
                source_type: "goods_receipt",
                source_id: receipt_id,
                created_by: actor.user_id,
            },
            at,
            atlas_inventory::Cost::Total(
                (qty * price * ordered / base * po_rate).round_dp_with_strategy(
                    2,
                    rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                ),
            ),
        )
        .await?;
    }

    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_order_lines WHERE purchase_order_id = $1 AND received_quantity < base_quantity",
    )
    .bind(purchase_order_id)
    .fetch_one(&mut *c)
    .await?;
    let new_status = if open == 0 {
        "received"
    } else {
        "partially_received"
    };
    sqlx::query("UPDATE purchase_orders SET status = $2, updated_at = now() WHERE id = $1")
        .bind(purchase_order_id)
        .bind(new_status)
        .execute(&mut *c)
        .await?;

    let payload = serde_json::json!({
        "number": number,
        "purchase_order_id": purchase_order_id,
        "warehouse_id": warehouse_id,
        "lines": rows.iter().map(|(lid, pid, ..)| serde_json::json!({
            "product_id": pid,
            "quantity": input.lines.iter().find(|l| l.purchase_order_line_id == *lid).map(|l| l.quantity.normalize().to_string()),
        })).collect::<Vec<_>>(),
    });
    actor
        .record(
            c,
            "goods_receipt.created",
            "goods_receipt",
            receipt_id,
            serde_json::json!({ "number": number, "order_status": new_status }),
        )
        .await?;
    atlas_reliability::enqueue(
        c,
        "goods_receipt.posted",
        "goods_receipt",
        receipt_id,
        payload,
    )
    .await?;
    atlas_reliability::complete(c, &scope, key, receipt_id).await?;
    Ok(Received::Created(get_receipt(c, receipt_id).await?))
}

/// Reverses a whole goods receipt in ONE transaction: counter-movements take the stock back out (the
/// original movements stay), the order's received quantities and status go back, and the reversal is
/// recorded with its reason, audited and enqueued. Fails with a conflict if the stock is no longer
/// there (already used) or the receipt was already reversed. Idempotent like `receive`.
pub async fn reverse(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    receipt_id: Uuid,
    key: &str,
    reason: &str,
) -> Result<Received, ApiError> {
    check_key(key)?;
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("a reason of 1-500 characters is required"));
    }
    let scope = format!("goods_receipt_reversal:{receipt_id}");
    let request = serde_json::json!({ "goods_receipt_id": receipt_id, "reason": reason });
    if let atlas_reliability::Claim::Replay(id) =
        atlas_reliability::claim(c, &scope, key, &request).await?
    {
        return Ok(Received::Replayed(get_receipt(c, id).await?));
    }

    let (purchase_order_id, warehouse_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT purchase_order_id, warehouse_id FROM goods_receipts WHERE id = $1")
            .bind(receipt_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("goods receipt"))?;
    // Same lock order as `receive` (order row first), so the two never deadlock.
    lock_status(c, purchase_order_id).await?;
    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM goods_receipt_reversals WHERE goods_receipt_id = $1)",
    )
    .bind(receipt_id)
    .fetch_one(&mut *c)
    .await?;
    if already {
        return Err(ApiError::Conflict(
            "this receipt was already reversed".into(),
        ));
    }

    let lines: Vec<(Uuid, Uuid, Decimal)> = sqlx::query_as(
        "SELECT purchase_order_line_id, product_id, quantity FROM goods_receipt_lines
         WHERE goods_receipt_id = $1 ORDER BY purchase_order_line_id",
    )
    .bind(receipt_id)
    .fetch_all(&mut *c)
    .await?;
    for (line_id, product_id, qty) in &lines {
        sqlx::query(
            "UPDATE purchase_order_lines SET received_quantity = received_quantity - $2 WHERE id = $1",
        )
        .bind(line_id)
        .bind(qty)
        .execute(&mut *c)
        .await?;
        atlas_inventory::post(
            c,
            &atlas_inventory::Posting {
                product_id: *product_id,
                warehouse_id,
                quantity: -*qty,
                movement_type: "reversal",
                source_type: "goods_receipt",
                source_id: receipt_id,
                created_by: actor.user_id,
            },
        )
        .await
        .map_err(|e| match e {
            ApiError::Conflict(_) => ApiError::Conflict(
                "cannot reverse: some of this stock has already left the warehouse".into(),
            ),
            other => other,
        })?;
    }
    sqlx::query(
        "INSERT INTO goods_receipt_reversals (tenant_id, goods_receipt_id, reason, reversed_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
    )
    .bind(receipt_id)
    .bind(reason)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;

    let (received, open): (Decimal, i64) = sqlx::query_as(
        "SELECT coalesce(sum(received_quantity), 0), count(*) FILTER (WHERE received_quantity < base_quantity)
         FROM purchase_order_lines WHERE purchase_order_id = $1",
    )
    .bind(purchase_order_id)
    .fetch_one(&mut *c)
    .await?;
    let new_status = if received.is_zero() {
        "approved"
    } else if open == 0 {
        "received"
    } else {
        "partially_received"
    };
    sqlx::query("UPDATE purchase_orders SET status = $2, updated_at = now() WHERE id = $1")
        .bind(purchase_order_id)
        .bind(new_status)
        .execute(&mut *c)
        .await?;

    actor
        .record(
            c,
            "goods_receipt.reversed",
            "goods_receipt",
            receipt_id,
            serde_json::json!({ "reason": reason, "order_status": new_status }),
        )
        .await?;
    atlas_reliability::enqueue(
        c,
        "goods_receipt.reversed",
        "goods_receipt",
        receipt_id,
        serde_json::json!({ "purchase_order_id": purchase_order_id, "reason": reason }),
    )
    .await?;
    atlas_reliability::complete(c, &scope, key, receipt_id).await?;
    Ok(Received::Created(get_receipt(c, receipt_id).await?))
}
