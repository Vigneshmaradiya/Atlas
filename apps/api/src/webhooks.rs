//! HTTP layer for webhook endpoints (ADR 0011). The rules, signing and sending live in `atlas_webhooks`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_webhooks::{Delivery, Endpoint, EndpointPatch, Local, NewEndpoint, WithSecret, EVENTS};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// The events an endpoint can subscribe to.
#[utoipa::path(get, path = "/webhook-events", operation_id = "list_webhook_events", security(("bearer" = [])), responses(
    (status = 200, body = Vec<String>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn events(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<Vec<&'static str>>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook.list_events",
    )
    .await?;
    Ok(Json(EVENTS.to_vec()))
}

/// Webhook endpoints of the organisation. Never includes the signing secret. Needs `webhook.manage`.
#[utoipa::path(get, path = "/webhook-endpoints", operation_id = "list_webhook_endpoints", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Endpoint>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<Vec<Endpoint>>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook_endpoint.list",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_webhooks::list_endpoints(&mut tx).await?))
}

/// Adds an endpoint. The response carries its signing secret, once. Needs `webhook.manage`; 422 for a bad address or event.
#[utoipa::path(post, path = "/webhook-endpoints", operation_id = "create_webhook_endpoint", security(("bearer" = [])), request_body = NewEndpoint, responses(
    (status = 201, body = WithSecret), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<NewEndpoint>,
) -> Result<(StatusCode, Json<WithSecret>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook_endpoint.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let made = atlas_webhooks::create_endpoint(&mut tx, &actor, body, Local::from_env()).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Changes an endpoint's address, events or description, switches it on or off, or replaces its secret (returned once).
/// Needs `webhook.manage`.
#[utoipa::path(patch, path = "/webhook-endpoints/{id}", operation_id = "update_webhook_endpoint", security(("bearer" = [])), request_body = EndpointPatch,
    params(("id" = Uuid, Path, description = "Webhook endpoint id")), responses(
    (status = 200, body = WithSecret), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<EndpointPatch>,
) -> Result<Json<WithSecret>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook_endpoint.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let r = atlas_webhooks::update_endpoint(&mut tx, &actor, id, body, Local::from_env()).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// The newest deliveries of an endpoint (100 at most). Needs `webhook.manage`.
#[utoipa::path(get, path = "/webhook-endpoints/{id}/deliveries", operation_id = "list_webhook_deliveries", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Webhook endpoint id")), responses(
    (status = 200, body = Vec<Delivery>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn deliveries(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Vec<Delivery>>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook_delivery.list",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_webhooks::list_deliveries(&mut tx, id).await?))
}

/// Sends a failed delivery again. Needs `webhook.manage`; 409 unless the delivery failed.
#[utoipa::path(post, path = "/webhook-deliveries/{id}/retry", operation_id = "retry_webhook_delivery", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Webhook delivery id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn retry(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "webhook.manage",
        Scope::Tenant,
        "webhook_delivery.retry",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_webhooks::retry_delivery(&mut tx, &actor, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
