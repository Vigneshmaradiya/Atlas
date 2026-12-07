//! HTTP layer for master data: authenticate, check permission, open the tenant transaction, call
//! the domain crate, commit. The rules themselves live in `atlas_master_data`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_master_data::{
    NewProduct, NewSupplier, NewUnit, NewUnitConversion, Product, ProductListParams, ProductPage,
    ProductPatch, Supplier, SupplierListParams, SupplierPage, SupplierPatch, Unit, UnitConversion,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Units of measure of the caller's tenant. Needs `product.read`.
#[utoipa::path(get, path = "/units", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Unit>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_units(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Unit>>, ApiError> {
    user.require("product.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_master_data::list_units(&mut tx).await?))
}

/// Creates a unit of measure. Needs `product.write`.
#[utoipa::path(post, path = "/units", security(("bearer" = [])), request_body = NewUnit, responses(
    (status = 201, body = Unit), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_unit(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewUnit>,
) -> Result<(StatusCode, Json<Unit>), ApiError> {
    user.authorize(&s, &rid.0, "product.write", Scope::Tenant, "unit.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let unit = atlas_master_data::create_unit(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(unit)))
}

/// Products of the caller's tenant: search (`q`), `active` filter, sorting and paging. Needs `product.read`.
#[utoipa::path(get, path = "/products", security(("bearer" = [])), params(ProductListParams), responses(
    (status = 200, body = ProductPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_products(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ProductListParams>,
) -> Result<Json<ProductPage>, ApiError> {
    user.require("product.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_master_data::list_products(&mut tx, &params).await?,
    ))
}

/// One product. Needs `product.read`.
#[utoipa::path(get, path = "/products/{id}", operation_id = "get_product", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Product id")),
    responses((status = 200, body = Product), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_product(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Product>, ApiError> {
    user.require("product.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_master_data::get_product(&mut tx, id).await?))
}

/// Creates a product. Needs `product.write`.
#[utoipa::path(post, path = "/products", security(("bearer" = [])), request_body = NewProduct, responses(
    (status = 201, body = Product), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_product(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewProduct>,
) -> Result<(StatusCode, Json<Product>), ApiError> {
    user.authorize(&s, &rid.0, "product.write", Scope::Tenant, "product.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_master_data::create_product(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(p)))
}

/// Renames or (de)activates a product. The unit cannot change. Needs `product.write`.
#[utoipa::path(patch, path = "/products/{id}", security(("bearer" = [])), request_body = ProductPatch,
    params(("id" = Uuid, Path, description = "Product id")),
    responses((status = 200, body = Product), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_product(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ProductPatch>,
) -> Result<Json<Product>, ApiError> {
    user.authorize(&s, &rid.0, "product.write", Scope::Tenant, "product.update")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_master_data::update_product(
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
    Ok(Json(p))
}

/// Suppliers of the caller's tenant: search (`q`), `active` filter, sorting and paging. Needs `supplier.read`.
#[utoipa::path(get, path = "/suppliers", security(("bearer" = [])), params(SupplierListParams), responses(
    (status = 200, body = SupplierPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_suppliers(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<SupplierListParams>,
) -> Result<Json<SupplierPage>, ApiError> {
    user.require("supplier.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_master_data::list_suppliers(&mut tx, &params).await?,
    ))
}

/// One supplier. Needs `supplier.read`.
#[utoipa::path(get, path = "/suppliers/{id}", operation_id = "get_supplier", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Supplier id")),
    responses((status = 200, body = Supplier), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_supplier(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Supplier>, ApiError> {
    user.require("supplier.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_master_data::get_supplier(&mut tx, id).await?))
}

/// Creates a supplier. Needs `supplier.write`.
#[utoipa::path(post, path = "/suppliers", security(("bearer" = [])), request_body = NewSupplier, responses(
    (status = 201, body = Supplier), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_supplier(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewSupplier>,
) -> Result<(StatusCode, Json<Supplier>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "supplier.write",
        Scope::Tenant,
        "supplier.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sup = atlas_master_data::create_supplier(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(sup)))
}

/// Updates a supplier; an empty email or phone clears it. Needs `supplier.write`.
#[utoipa::path(patch, path = "/suppliers/{id}", security(("bearer" = [])), request_body = SupplierPatch,
    params(("id" = Uuid, Path, description = "Supplier id")),
    responses((status = 200, body = Supplier), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_supplier(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<SupplierPatch>,
) -> Result<Json<Supplier>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "supplier.write",
        Scope::Tenant,
        "supplier.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sup = atlas_master_data::update_supplier(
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
    Ok(Json(sup))
}

/// Unit conversions (1 `from` = `factor` `to`). Needs `product.read`.
#[utoipa::path(get, path = "/unit-conversions", security(("bearer" = [])), responses(
    (status = 200, body = Vec<UnitConversion>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_unit_conversions(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<UnitConversion>>, ApiError> {
    user.require("product.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_master_data::list_unit_conversions(&mut tx).await?,
    ))
}

/// Adds a conversion between two units. One per ordered pair (409 if it exists). Needs `product.write`.
#[utoipa::path(post, path = "/unit-conversions", security(("bearer" = [])), request_body = NewUnitConversion, responses(
    (status = 201, body = UnitConversion), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_unit_conversion(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewUnitConversion>,
) -> Result<(StatusCode, Json<UnitConversion>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "product.write",
        Scope::Tenant,
        "unit_conversion.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_master_data::create_unit_conversion(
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
