//! HTTP layer for the approval workflow (ADR 0017): the caller's inbox, an order's approval progress and the policy.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_procurement::approvals::{
    InboxPage, InboxParams, PolicyInput, PolicyView, Progress, SendBackInput,
};
use atlas_procurement::PurchaseOrder;
use axum::{extract::State, Extension, Json};
use uuid::Uuid;

/// Draft orders the caller can decide now, oldest first. Needs `purchase_order.approve`.
#[utoipa::path(get, path = "/approvals/inbox", operation_id = "approvals_inbox", security(("bearer" = [])), params(InboxParams), responses(
    (status = 200, body = InboxPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn inbox(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<InboxParams>,
) -> Result<Json<InboxPage>, ApiError> {
    user.require("purchase_order.approve", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::approvals::inbox(&mut tx, user.user_id, &params).await?,
    ))
}

/// The steps an order needs, who decided each, and whether the caller can decide the next one. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}/approval", operation_id = "purchase_order_approval", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = Progress), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn progress(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Progress>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let holds = user.permissions.contains("purchase_order.approve");
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::approvals::progress(&mut tx, id, user.user_id, holds).await?,
    ))
}

/// An approver who may decide the next step returns a draft to its creator with a reason; decisions are cleared and the
/// order waits for the creator's edit. Needs `purchase_order.approve`.
#[utoipa::path(post, path = "/purchase-orders/{id}/send-back", operation_id = "purchase_order_send_back", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")), request_body = SendBackInput,
    responses((status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn send_back(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<SendBackInput>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.approve",
        Scope::Tenant,
        "purchase_order.send_back",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let po = atlas_procurement::approvals::send_back(&mut tx, &actor, id, &body.reason).await?;
    tx.commit().await?;
    Ok(Json(po))
}

/// The tenant's approval policy for purchase orders (the default when none is set). Needs `purchase_order.read`.
#[utoipa::path(get, path = "/approval-policy", operation_id = "get_approval_policy", security(("bearer" = [])), responses(
    (status = 200, body = PolicyView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_policy(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<PolicyView>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::approvals::get_policy(&mut tx).await?,
    ))
}

/// Replaces the approval policy; an empty list of steps restores the default. Needs `approval_policy.write`.
#[utoipa::path(put, path = "/approval-policy", operation_id = "put_approval_policy", security(("bearer" = [])), request_body = PolicyInput, responses(
    (status = 200, body = PolicyView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_policy(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<PolicyInput>,
) -> Result<Json<PolicyView>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "approval_policy.write",
        Scope::Tenant,
        "approval_policy.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let view = atlas_procurement::approvals::put_policy(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok(Json(view))
}
