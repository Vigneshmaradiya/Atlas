//! Master data: units of measure and products. Rules live here; callers pass a connection that
//! is already inside a tenant transaction (`atlas_database::begin_tenant`), so RLS scopes every query.
pub mod custom_fields;

use atlas_audit::Actor;
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Unit {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewUnit {
    /// 1-10 characters, letters and digits; stored upper-case (e.g. `KG`).
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Product {
    pub id: Uuid,
    pub sku: String,
    pub name: String,
    pub unit_id: Uuid,
    pub unit_code: String,
    pub active: bool,
    /// Custom field values by key (ADR 0014); definitions come from `GET /custom-fields`.
    #[schema(value_type = std::collections::HashMap<String, serde_json::Value>)]
    pub extensions: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewProduct {
    /// Letters, digits, `.`, `_`, `-`; up to 40 characters; stored upper-case; unique per tenant.
    pub sku: String,
    pub name: String,
    /// The unit stock is counted in. Cannot be changed later.
    pub unit_id: Uuid,
    /// Custom field values by key. Required fields apply here.
    #[serde(default)]
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProductPatch {
    pub name: Option<String>,
    pub active: Option<bool>,
    /// Custom field values to change, by key; others stay. `null` removes a value.
    #[serde(default)]
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

use atlas_errors::validate;

fn bad(msg: &str) -> ApiError {
    ApiError::Validation(msg.into())
}

/// Lower-cased address with one `@`, something on both sides and a dotted domain.
fn valid_email(raw: &str) -> Result<String, ApiError> {
    let e = raw.trim().to_lowercase();
    let ok = e.len() <= 254
        && !e.contains(char::is_whitespace)
        && e.split_once('@').is_some_and(|(l, d)| {
            !l.is_empty()
                && !d.contains('@')
                && d.contains('.')
                && !d.starts_with('.')
                && !d.ends_with('.')
        });
    if ok {
        Ok(e)
    } else {
        Err(bad("email is not valid"))
    }
}

fn valid_phone(raw: &str) -> Result<String, ApiError> {
    let p = raw.trim();
    if p.is_empty() || p.chars().count() > 30 {
        return Err(bad("phone must be 1-30 characters"));
    }
    Ok(p.to_owned())
}

/// Optional text on a patch: absent = leave alone, empty = clear, otherwise validate.
/// Returns (change?, new value).
fn patch_text(
    raw: Option<&str>,
    check: fn(&str) -> Result<String, ApiError>,
) -> Result<(bool, Option<String>), ApiError> {
    match raw {
        None => Ok((false, None)),
        Some(s) if s.trim().is_empty() => Ok((true, None)),
        Some(s) => Ok((true, Some(check(s)?))),
    }
}

pub async fn list_units(c: &mut PgConnection) -> Result<Vec<Unit>, ApiError> {
    Ok(
        sqlx::query_as("SELECT id, code, name FROM units_of_measure ORDER BY code")
            .fetch_all(c)
            .await?,
    )
}

pub async fn create_unit(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewUnit,
) -> Result<Unit, ApiError> {
    let (code, name) = (
        validate::code(&input.code, "unit code", 10, false)?,
        validate::name(&input.name, 100)?,
    );
    let unit: Unit = sqlx::query_as(
        "INSERT INTO units_of_measure (tenant_id, code, name)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2) RETURNING id, code, name",
    )
    .bind(&code)
    .bind(&name)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "unit.created",
            "unit",
            unit.id,
            serde_json::json!({ "code": code }),
        )
        .await?;
    Ok(unit)
}

// A macro (not a const) so `concat!` can build compile-time SQL: sqlx refuses runtime-built strings.
macro_rules! product_select {
    () => {
        "SELECT p.id, p.sku, p.name, p.uom_id AS unit_id, u.code AS unit_code, p.active, p.extensions
         FROM products p JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id"
    };
}

/// Filters, sorting and paging for `list_products`. `q` matches sku or name (case-insensitive).
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ProductListParams {
    pub q: Option<String>,
    /// true for active products only, false for inactive only; leave out for both.
    pub active: Option<bool>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
    /// sku, name, unit or status. Default: sku.
    pub sort: Option<String>,
    /// asc (default) or desc.
    pub dir: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProductPage {
    pub items: Vec<Product>,
    /// Products matching all filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    /// Active and inactive products matching `q` only, for the tabs above the list.
    pub active_count: i64,
    pub inactive_count: i64,
}

pub async fn list_products(
    c: &mut PgConnection,
    p: &ProductListParams,
) -> Result<ProductPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    // The ORDER BY comes from this closed list, never from the request text.
    let direction = match p.dir.as_deref() {
        None | Some("asc") => "ASC",
        Some("desc") => "DESC",
        Some(_) => return Err(bad("dir must be asc or desc")),
    };
    let order = match p.sort.as_deref() {
        None | Some("sku") => format!("p.sku {direction}"),
        Some("name") => format!("p.name {direction}, p.sku"),
        Some("unit") => format!("u.code {direction}, p.sku"),
        Some("status") => format!("p.active {direction}, p.sku"),
        Some(_) => return Err(bad("unknown sort column")),
    };
    let pattern = like_pattern(p.q.as_deref());
    let (active_count, inactive_count): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE active), count(*) FILTER (WHERE NOT active) FROM products
         WHERE ($1::text IS NULL OR sku ILIKE $1 OR name ILIKE $1)",
    )
    .bind(&pattern)
    .fetch_one(&mut *c)
    .await?;
    let total = match p.active {
        None => active_count + inactive_count,
        Some(true) => active_count,
        Some(false) => inactive_count,
    };
    // `order` is built only from the closed list above, so the formatted SQL carries no request text.
    let sql = format!(
        "{} WHERE ($1::text IS NULL OR p.sku ILIKE $1 OR p.name ILIKE $1)
           AND ($2::bool IS NULL OR p.active = $2)
         ORDER BY {order} LIMIT $3 OFFSET $4",
        product_select!()
    );
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&pattern)
        .bind(p.active)
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *c)
        .await?;
    Ok(ProductPage {
        items,
        total,
        limit,
        offset,
        active_count,
        inactive_count,
    })
}

pub async fn get_product(c: &mut PgConnection, id: Uuid) -> Result<Product, ApiError> {
    sqlx::query_as(concat!(product_select!(), " WHERE p.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("product"))
}

pub async fn create_product(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewProduct,
) -> Result<Product, ApiError> {
    let (sku, name) = (
        validate::code(&input.sku, "sku", 40, true)?,
        validate::name(&input.name, 200)?,
    );
    let given = input.extensions.unwrap_or_default();
    let extensions = custom_fields::merge_extensions(c, "product", &given, None).await?;
    // The composite FK (tenant_id, uom_id) rejects another tenant's unit.
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO products (tenant_id, sku, name, uom_id, extensions)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(&sku)
    .bind(&name)
    .bind(input.unit_id)
    .bind(&extensions)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "product.created",
            "product",
            id,
            serde_json::json!({ "sku": sku, "name": name, "extensions": given }),
        )
        .await?;
    get_product(c, id).await
}

pub async fn update_product(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: ProductPatch,
) -> Result<Product, ApiError> {
    let name = patch
        .name
        .as_deref()
        .map(|n| validate::name(n, 200))
        .transpose()?;
    let extensions = match &patch.extensions {
        None => None,
        Some(given) => {
            let cur: serde_json::Value =
                sqlx::query_scalar("SELECT extensions FROM products WHERE id = $1 FOR UPDATE")
                    .bind(id)
                    .fetch_optional(&mut *c)
                    .await?
                    .ok_or(ApiError::NotFound("product"))?;
            Some(custom_fields::merge_extensions(c, "product", given, Some(&cur)).await?)
        }
    };
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE products SET name = COALESCE($2, name), active = COALESCE($3, active),
           extensions = COALESCE($4, extensions), updated_at = now()
         WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .bind(&name)
    .bind(patch.active)
    .bind(&extensions)
    .fetch_optional(&mut *c)
    .await?;
    updated.ok_or(ApiError::NotFound("product"))?;
    actor
        .record(
            c,
            "product.updated",
            "product",
            id,
            serde_json::json!({ "name": name, "active": patch.active, "extensions": patch.extensions }),
        )
        .await?;
    get_product(c, id).await
}

// ---- Suppliers -------------------------------------------------------------------------------

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Supplier {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub active: bool,
    /// Custom field values by key (ADR 0014); definitions come from `GET /custom-fields`.
    #[schema(value_type = std::collections::HashMap<String, serde_json::Value>)]
    pub extensions: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewSupplier {
    /// Letters, digits, `.`, `_`, `-`; up to 20 characters; stored upper-case; unique per tenant.
    pub code: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Custom field values by key. Required fields apply here.
    #[serde(default)]
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SupplierPatch {
    pub name: Option<String>,
    /// Absent: unchanged. Empty string: cleared.
    pub email: Option<String>,
    /// Absent: unchanged. Empty string: cleared.
    pub phone: Option<String>,
    pub active: Option<bool>,
    /// Custom field values to change, by key; others stay. `null` removes a value.
    #[serde(default)]
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

macro_rules! supplier_select {
    () => {
        "SELECT id, code, name, email, phone, active, extensions FROM suppliers"
    };
}

/// `%q%` for an ILIKE search, with LIKE wildcards escaped so a search for "50%" finds "50%", not everything.
fn like_pattern(q: Option<&str>) -> Option<String> {
    q.map(str::trim).filter(|q| !q.is_empty()).map(|q| {
        format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    })
}

/// Filters, sorting and paging for `list_suppliers`. `q` matches code, name or email (case-insensitive).
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SupplierListParams {
    pub q: Option<String>,
    /// true for active suppliers only, false for inactive only; leave out for both.
    pub active: Option<bool>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
    /// code, name or status. Default: code.
    pub sort: Option<String>,
    /// asc (default) or desc.
    pub dir: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SupplierPage {
    pub items: Vec<Supplier>,
    /// Suppliers matching all filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    /// Active and inactive suppliers matching `q` only, for the tabs above the list.
    pub active_count: i64,
    pub inactive_count: i64,
}

pub async fn list_suppliers(
    c: &mut PgConnection,
    p: &SupplierListParams,
) -> Result<SupplierPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    // The ORDER BY comes from this closed list, never from the request text.
    let direction = match p.dir.as_deref() {
        None | Some("asc") => "ASC",
        Some("desc") => "DESC",
        Some(_) => return Err(bad("dir must be asc or desc")),
    };
    let order = match p.sort.as_deref() {
        None | Some("code") => format!("code {direction}"),
        Some("name") => format!("name {direction}, code"),
        Some("status") => format!("active {direction}, code"),
        Some(_) => return Err(bad("unknown sort column")),
    };
    let pattern = like_pattern(p.q.as_deref());
    let (active_count, inactive_count): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE active), count(*) FILTER (WHERE NOT active) FROM suppliers
         WHERE ($1::text IS NULL OR code ILIKE $1 OR name ILIKE $1 OR email ILIKE $1)",
    )
    .bind(&pattern)
    .fetch_one(&mut *c)
    .await?;
    let total = match p.active {
        None => active_count + inactive_count,
        Some(true) => active_count,
        Some(false) => inactive_count,
    };
    // `order` is built only from the closed list above, so the formatted SQL carries no request text.
    let sql = format!(
        "{} WHERE ($1::text IS NULL OR code ILIKE $1 OR name ILIKE $1 OR email ILIKE $1)
           AND ($2::bool IS NULL OR active = $2)
         ORDER BY {order} LIMIT $3 OFFSET $4",
        supplier_select!()
    );
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&pattern)
        .bind(p.active)
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *c)
        .await?;
    Ok(SupplierPage {
        items,
        total,
        limit,
        offset,
        active_count,
        inactive_count,
    })
}

pub async fn get_supplier(c: &mut PgConnection, id: Uuid) -> Result<Supplier, ApiError> {
    sqlx::query_as(concat!(supplier_select!(), " WHERE id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("supplier"))
}

pub async fn create_supplier(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewSupplier,
) -> Result<Supplier, ApiError> {
    let code = validate::code(&input.code, "supplier code", 20, true)?;
    let name = validate::name(&input.name, 200)?;
    let email = input.email.as_deref().map(valid_email).transpose()?;
    let phone = input.phone.as_deref().map(valid_phone).transpose()?;
    let given = input.extensions.unwrap_or_default();
    let extensions = custom_fields::merge_extensions(c, "supplier", &given, None).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO suppliers (tenant_id, code, name, email, phone, extensions)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(&code)
    .bind(&name)
    .bind(&email)
    .bind(&phone)
    .bind(&extensions)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "supplier.created",
            "supplier",
            id,
            serde_json::json!({ "code": code, "name": name, "extensions": given }),
        )
        .await?;
    get_supplier(c, id).await
}

pub async fn update_supplier(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: SupplierPatch,
) -> Result<Supplier, ApiError> {
    let name = patch
        .name
        .as_deref()
        .map(|n| validate::name(n, 200))
        .transpose()?;
    let (set_email, email) = patch_text(patch.email.as_deref(), valid_email)?;
    let (set_phone, phone) = patch_text(patch.phone.as_deref(), valid_phone)?;
    let extensions = match &patch.extensions {
        None => None,
        Some(given) => {
            let cur: serde_json::Value =
                sqlx::query_scalar("SELECT extensions FROM suppliers WHERE id = $1 FOR UPDATE")
                    .bind(id)
                    .fetch_optional(&mut *c)
                    .await?
                    .ok_or(ApiError::NotFound("supplier"))?;
            Some(custom_fields::merge_extensions(c, "supplier", given, Some(&cur)).await?)
        }
    };
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE suppliers SET name = COALESCE($2, name),
           email = CASE WHEN $3 THEN $4 ELSE email END,
           phone = CASE WHEN $5 THEN $6 ELSE phone END,
           active = COALESCE($7, active), extensions = COALESCE($8, extensions), updated_at = now()
         WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .bind(&name)
    .bind(set_email)
    .bind(&email)
    .bind(set_phone)
    .bind(&phone)
    .bind(patch.active)
    .bind(&extensions)
    .fetch_optional(&mut *c)
    .await?;
    updated.ok_or(ApiError::NotFound("supplier"))?;
    actor
        .record(
            c,
            "supplier.updated",
            "supplier",
            id,
            serde_json::json!({ "name": name, "active": patch.active, "extensions": patch.extensions }),
        )
        .await?;
    get_supplier(c, id).await
}

// ---- Unit conversions ------------------------------------------------------------------------

use rust_decimal::Decimal;

/// "1 `from_code` = `factor` `to_code`", e.g. 1 BOX = 12 PCS.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct UnitConversion {
    pub id: Uuid,
    pub from_unit_id: Uuid,
    pub from_code: String,
    pub to_unit_id: Uuid,
    pub to_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12")]
    pub factor: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewUnitConversion {
    pub from_unit_id: Uuid,
    pub to_unit_id: Uuid,
    /// Greater than 0, at most 6 decimal places. A string, e.g. `"12"`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12")]
    pub factor: Decimal,
}

macro_rules! conversion_select {
    () => {
        "SELECT c.id, c.from_uom_id AS from_unit_id, f.code AS from_code, c.to_uom_id AS to_unit_id, t.code AS to_code, c.factor
         FROM unit_conversions c
         JOIN units_of_measure f ON f.tenant_id = c.tenant_id AND f.id = c.from_uom_id
         JOIN units_of_measure t ON t.tenant_id = c.tenant_id AND t.id = c.to_uom_id"
    };
}

pub async fn list_unit_conversions(c: &mut PgConnection) -> Result<Vec<UnitConversion>, ApiError> {
    Ok(
        sqlx::query_as(concat!(conversion_select!(), " ORDER BY f.code, t.code"))
            .fetch_all(c)
            .await?,
    )
}

pub async fn create_unit_conversion(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewUnitConversion,
) -> Result<UnitConversion, ApiError> {
    if input.from_unit_id == input.to_unit_id {
        return Err(bad("a unit cannot be converted to itself"));
    }
    if input.factor <= Decimal::ZERO
        || input.factor >= Decimal::from(1_000_000_000_i64)
        || input.factor.normalize().scale() > 6
    {
        return Err(bad(
            "factor must be greater than 0 with at most 6 decimal places",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO unit_conversions (tenant_id, from_uom_id, to_uom_id, factor)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3) RETURNING id",
    )
    .bind(input.from_unit_id)
    .bind(input.to_unit_id)
    .bind(input.factor)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "unit_conversion.created",
            "unit_conversion",
            id,
            serde_json::json!({ "factor": input.factor.to_string() }),
        )
        .await?;
    Ok(
        sqlx::query_as(concat!(conversion_select!(), " WHERE c.id = $1"))
            .bind(id)
            .fetch_one(c)
            .await?,
    )
}
