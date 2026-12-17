//! Signature images on printed documents (ADR 0060). A person manages only their own; everyone else sees it only through
//! a document's signers: the creator and the approvers recorded for that document, never a list of users.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::ApiPath;
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_procurement::approvals::{signers, Signers};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderValue},
    response::{IntoResponse, Response},
    Extension, Json,
};
use uuid::Uuid;

/// A stored image as a response; `nosniff` and a sandbox policy keep it inert if opened directly.
fn image((kind, bytes): (String, Vec<u8>)) -> Result<Response, ApiError> {
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_str(&kind).map_err(ApiError::internal)?,
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// The caller's own signature image. 404 when none is stored.
#[utoipa::path(get, path = "/me/signature", operation_id = "get_own_signature", security(("bearer" = [])), responses(
    (status = 200, content_type = "application/octet-stream", body = Vec<u8>, description = "PNG or JPEG"),
    (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_own(State(s): State<AppState>, user: AuthUser) -> Result<Response, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let sig = atlas_administration::signature::get(&mut tx, user.user_id)
        .await?
        .ok_or(ApiError::NotFound("signature"))?;
    image(sig)
}

/// Sets the caller's own signature from the raw request body (PNG or JPEG, at most 200 KB; the type is read from the
/// bytes). Any signed-in user, for themselves only.
#[utoipa::path(put, path = "/me/signature", operation_id = "put_own_signature", security(("bearer" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_own(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    body: Bytes,
) -> Result<axum::http::StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::signature::set_own(&mut tx, &actor, &body).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Removes the caller's own signature. 404 when there is none.
#[utoipa::path(delete, path = "/me/signature", operation_id = "delete_own_signature", security(("bearer" = [])), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn delete_own(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<axum::http::StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::signature::remove_own(&mut tx, &actor).await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// Who prepared (created) and who approved a purchase order, with when. For the print sheet. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}/signers", operation_id = "purchase_order_signers", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = Signers), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn po_signers(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Signers>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(signers(&mut tx, id).await?))
}

/// The signature image of one signer of this order. 404 unless that person created or approved this very order, or has
/// no signature. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}/signers/{user_id}/signature", operation_id = "purchase_order_signer_signature",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id"), ("user_id" = Uuid, Path, description = "A signer of the order")),
    responses((status = 200, content_type = "application/octet-stream", body = Vec<u8>, description = "PNG or JPEG"),
    (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn po_signature(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath((id, signer)): ApiPath<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let sg = signers(&mut tx, id).await?;
    if sg.prepared.user_id != signer && !sg.authorised.iter().any(|a| a.user_id == signer) {
        return Err(ApiError::NotFound("signature"));
    }
    let sig = atlas_administration::signature::get(&mut tx, signer)
        .await?
        .ok_or(ApiError::NotFound("signature"))?;
    image(sig)
}
