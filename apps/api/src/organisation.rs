//! HTTP layer for companies and warehouses: authenticate, check permission, open the tenant
//! transaction, call `atlas_organisation`, commit.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_organisation::{Company, NewCompany, NewWarehouse, Warehouse, WarehousePatch};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Companies of the caller's tenant. Needs `company.read`.
#[utoipa::path(get, path = "/companies", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Company>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_companies(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Company>>, ApiError> {
    user.require("company.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_organisation::list_companies(&mut tx).await?))
}

/// Creates a company and its audit entry in one transaction. Needs `company.write`.
#[utoipa::path(post, path = "/companies", security(("bearer" = [])), request_body = NewCompany, responses(
    (status = 201, body = Company), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn create_company(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewCompany>,
) -> Result<(StatusCode, Json<Company>), ApiError> {
    user.authorize(&s, &rid.0, "company.write", Scope::Tenant, "company.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_organisation::create_company(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(c)))
}

/// Warehouses of the caller's tenant. Needs `warehouse.read`.
#[utoipa::path(get, path = "/warehouses", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Warehouse>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_warehouses(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Warehouse>>, ApiError> {
    user.require("warehouse.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_organisation::list_warehouses(&mut tx).await?))
}

/// Creates a warehouse under one of the tenant's companies. Needs `warehouse.write`.
#[utoipa::path(post, path = "/warehouses", security(("bearer" = [])), request_body = NewWarehouse, responses(
    (status = 201, body = Warehouse), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_warehouse(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewWarehouse>,
) -> Result<(StatusCode, Json<Warehouse>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "warehouse.write",
        Scope::Tenant,
        "warehouse.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let w = atlas_organisation::create_warehouse(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(w)))
}

/// Renames or (de)activates a warehouse. Needs `warehouse.write`.
#[utoipa::path(patch, path = "/warehouses/{id}", security(("bearer" = [])), request_body = WarehousePatch,
    params(("id" = Uuid, Path, description = "Warehouse id")),
    responses((status = 200, body = Warehouse), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_warehouse(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<WarehousePatch>,
) -> Result<Json<Warehouse>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "warehouse.write",
        Scope::Tenant,
        "warehouse.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let w = atlas_organisation::update_warehouse(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(w))
}
