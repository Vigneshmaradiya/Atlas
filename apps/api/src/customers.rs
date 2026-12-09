//! HTTP layer for customers (ADR 0032). The rules live in `atlas_master_data::customers`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_master_data::customers::{
    Customer, CustomerListParams, CustomerPage, CustomerPatch, NewCustomer,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Customers: search (`q`), `active` filter and paging. Needs `customer.read`.
#[utoipa::path(get, path = "/customers", operation_id = "list_customers", security(("bearer" = [])), params(CustomerListParams), responses(
    (status = 200, body = CustomerPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<CustomerListParams>,
) -> Result<Json<CustomerPage>, ApiError> {
    user.require("customer.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_master_data::customers::list(&mut tx, &params).await?,
    ))
}

/// One customer. Needs `customer.read`.
#[utoipa::path(get, path = "/customers/{id}", operation_id = "get_customer", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Customer id")),
    responses((status = 200, body = Customer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Customer>, ApiError> {
    user.require("customer.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_master_data::customers::get(&mut tx, id).await?))
}

/// Creates a customer. Needs `customer.write`.
#[utoipa::path(post, path = "/customers", operation_id = "create_customer", security(("bearer" = [])), request_body = NewCustomer, responses(
    (status = 201, body = Customer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewCustomer>,
) -> Result<(StatusCode, Json<Customer>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "customer.write",
        Scope::Tenant,
        "customer.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_master_data::customers::create(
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

/// Changes a customer's name, contact, terms, credit limit or active flag. Needs `customer.write`.
#[utoipa::path(patch, path = "/customers/{id}", operation_id = "update_customer", security(("bearer" = [])), request_body = CustomerPatch,
    params(("id" = Uuid, Path, description = "Customer id")),
    responses((status = 200, body = Customer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CustomerPatch>,
) -> Result<Json<Customer>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "customer.write",
        Scope::Tenant,
        "customer.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_master_data::customers::update(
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
    Ok(Json(c))
}
