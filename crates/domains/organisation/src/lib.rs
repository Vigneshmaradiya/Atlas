//! Organisation structure: legal companies and their warehouses. Callers pass a connection that is
//! already inside a tenant transaction (`atlas_database::begin_tenant`), so RLS scopes every query.
pub mod branding;

use atlas_audit::Actor;
use atlas_errors::{validate, ApiError};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Company {
    pub id: Uuid,
    pub name: String,
    /// The ledger currency (ADR 0057).
    pub base_currency: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewCompany {
    /// 1-200 characters after trimming.
    pub name: String,
}

pub async fn list_companies(c: &mut PgConnection) -> Result<Vec<Company>, ApiError> {
    Ok(
        sqlx::query_as("SELECT id, name, base_currency FROM companies ORDER BY name")
            .fetch_all(c)
            .await?,
    )
}

pub async fn create_company(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewCompany,
) -> Result<Company, ApiError> {
    let name = validate::name(&input.name, 200)?;
    let company: Company = sqlx::query_as(
        "INSERT INTO companies (tenant_id, name)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1) RETURNING id, name, base_currency",
    )
    .bind(&name)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "company.created",
            "company",
            company.id,
            serde_json::json!({ "name": name }),
        )
        .await?;
    Ok(company)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Warehouse {
    pub id: Uuid,
    pub company_id: Uuid,
    pub company_name: String,
    pub code: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewWarehouse {
    /// The legal company that owns this warehouse. Cannot be changed later.
    pub company_id: Uuid,
    /// Letters, digits, `.`, `_`, `-`; up to 20 characters; stored upper-case; unique per tenant.
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct WarehousePatch {
    pub name: Option<String>,
    pub active: Option<bool>,
}

macro_rules! warehouse_select {
    () => {
        "SELECT w.id, w.company_id, c.name AS company_name, w.code, w.name, w.active
         FROM warehouses w JOIN companies c ON c.tenant_id = w.tenant_id AND c.id = w.company_id"
    };
}

pub async fn list_warehouses(c: &mut PgConnection) -> Result<Vec<Warehouse>, ApiError> {
    Ok(
        sqlx::query_as(concat!(warehouse_select!(), " ORDER BY w.code"))
            .fetch_all(c)
            .await?,
    )
}

async fn get_warehouse(c: &mut PgConnection, id: Uuid) -> Result<Warehouse, ApiError> {
    sqlx::query_as(concat!(warehouse_select!(), " WHERE w.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("warehouse"))
}

pub async fn create_warehouse(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewWarehouse,
) -> Result<Warehouse, ApiError> {
    let code = validate::code(&input.code, "warehouse code", 20, true)?;
    let name = validate::name(&input.name, 200)?;
    // The composite FK (tenant_id, company_id) rejects another tenant's company.
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO warehouses (tenant_id, company_id, code, name)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3) RETURNING id",
    )
    .bind(input.company_id)
    .bind(&code)
    .bind(&name)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "warehouse.created",
            "warehouse",
            id,
            serde_json::json!({ "code": code, "name": name }),
        )
        .await?;
    get_warehouse(c, id).await
}

pub async fn update_warehouse(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: WarehousePatch,
) -> Result<Warehouse, ApiError> {
    let name = patch
        .name
        .as_deref()
        .map(|n| validate::name(n, 200))
        .transpose()?;
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE warehouses SET name = COALESCE($2, name), active = COALESCE($3, active), updated_at = now()
         WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .bind(&name)
    .bind(patch.active)
    .fetch_optional(&mut *c)
    .await?;
    updated.ok_or(ApiError::NotFound("warehouse"))?;
    actor
        .record(
            c,
            "warehouse.updated",
            "warehouse",
            id,
            serde_json::json!({ "name": name, "active": patch.active }),
        )
        .await?;
    get_warehouse(c, id).await
}
