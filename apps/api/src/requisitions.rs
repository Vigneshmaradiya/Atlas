//! HTTP layer for purchase requisitions (ADR 0021). The rules live in `atlas_procurement::requisitions`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_procurement::requisitions::{
    ConvertInput, ListParams, Rejection, Requisition, RequisitionInput, RequisitionPage,
    RequisitionPolicy, RequisitionPolicyInput,
};
use atlas_procurement::PurchaseOrder;
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Purchase requisitions, newest first, with optional search by number, `status` filter and paging. Needs `requisition.read`.
#[utoipa::path(get, path = "/purchase-requisitions", operation_id = "list_purchase_requisitions", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = RequisitionPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<RequisitionPage>, ApiError> {
    user.require("requisition.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::requisitions::list(&mut tx, &params).await?,
    ))
}

/// One requisition with its lines. Needs `requisition.read`.
#[utoipa::path(get, path = "/purchase-requisitions/{id}", operation_id = "get_purchase_requisition", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Requisition>, ApiError> {
    user.require("requisition.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::requisitions::get(&mut tx, id).await?,
    ))
}

/// Creates a draft requisition and numbers it (`PR-000001`). Needs `requisition.write`.
#[utoipa::path(post, path = "/purchase-requisitions", operation_id = "create_purchase_requisition", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = RequisitionInput, responses(
    (status = 201, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<RequisitionInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.write",
        Scope::Tenant,
        "purchase_requisition.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let r = atlas_procurement::requisitions::create_requisition(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &r).await?;
    tx.commit().await?;
    Ok(res)
}

/// Replaces a draft's content and lines. Other statuses are refused (409). Needs `requisition.write`.
#[utoipa::path(put, path = "/purchase-requisitions/{id}", operation_id = "update_purchase_requisition", security(("bearer" = [])), request_body = RequisitionInput,
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<RequisitionInput>,
) -> Result<Json<Requisition>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.write",
        Scope::Tenant,
        "purchase_requisition.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::update_draft(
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
    Ok(Json(r))
}

/// Asks for approval (draft -> submitted). Only the creator submits. Needs `requisition.write`.
#[utoipa::path(post, path = "/purchase-requisitions/{id}/submit", operation_id = "submit_purchase_requisition", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn submit(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Requisition>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.write",
        Scope::Tenant,
        "purchase_requisition.submit",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::submit(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Approves a submitted requisition. The creator cannot approve their own (409). Needs `requisition.approve`.
#[utoipa::path(post, path = "/purchase-requisitions/{id}/approve", operation_id = "approve_purchase_requisition", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn approve(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Requisition>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.approve",
        Scope::Tenant,
        "purchase_requisition.approve",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::approve(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Rejects a submitted requisition with a reason. Needs `requisition.approve`; the creator cannot reject their own (409).
#[utoipa::path(post, path = "/purchase-requisitions/{id}/reject", operation_id = "reject_purchase_requisition", security(("bearer" = [])), request_body = Rejection,
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn reject(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<Rejection>,
) -> Result<Json<Requisition>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.approve",
        Scope::Tenant,
        "purchase_requisition.reject",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::reject(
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
    Ok(Json(r))
}

/// Cancels a draft, submitted or approved requisition. The creator can withdraw their own; anyone with `requisition.approve` can cancel any. Needs `requisition.write` or `requisition.approve`.
#[utoipa::path(post, path = "/purchase-requisitions/{id}/cancel", operation_id = "cancel_purchase_requisition", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = Requisition), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Requisition>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "requisition.write",
        Scope::Tenant,
        "purchase_requisition.cancel",
    )
    .await?;
    let any = user.require("requisition.approve", Scope::Tenant).is_ok();
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::cancel(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        any,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Turns an approved requisition into ONE draft purchase order (409 if it was already converted). The caller gives the supplier and a price per line. Needs `purchase_order.write`.
#[utoipa::path(post, path = "/purchase-requisitions/{id}/convert", operation_id = "convert_purchase_requisition", security(("bearer" = [])), request_body = ConvertInput,
    params(("id" = Uuid, Path, description = "Requisition id")), responses(
    (status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn convert(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ConvertInput>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.write",
        Scope::Tenant,
        "purchase_requisition.convert",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_procurement::requisitions::convert(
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
    Ok(Json(r))
}

/// The requisition approval policy: the estimated amount from which two approvers are needed. Needs `requisition.read`.
#[utoipa::path(get, path = "/requisition-approval-policy", operation_id = "get_requisition_approval_policy", security(("bearer" = [])), responses(
    (status = 200, body = RequisitionPolicy), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_policy(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<RequisitionPolicy>, ApiError> {
    user.require("requisition.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::requisitions::get_policy(&mut tx).await?,
    ))
}

/// Sets the threshold from which a requisition needs two approvers; a null `min_amount` restores one approval. Needs `approval_policy.write`.
#[utoipa::path(put, path = "/requisition-approval-policy", operation_id = "put_requisition_approval_policy", security(("bearer" = [])), request_body = RequisitionPolicyInput, responses(
    (status = 200, body = RequisitionPolicy), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_policy(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<RequisitionPolicyInput>,
) -> Result<Json<RequisitionPolicy>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "approval_policy.write",
        Scope::Tenant,
        "requisition_approval_policy.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let view = atlas_procurement::requisitions::put_policy(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(view))
}
