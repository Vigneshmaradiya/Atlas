//! HTTP layer for branding and print texts (ADR 0044). Reading needs only a signed-in user (every printed document needs
//! it); changing needs `branding.write`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::ApiJson;
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_organisation::branding::{self, Branding, BrandingInput};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderValue},
    response::{IntoResponse, Response},
    Extension, Json,
};

/// The organisation's branding (empty defaults when none is set). Any signed-in user.
#[utoipa::path(get, path = "/branding", operation_id = "get_branding", security(("bearer" = [])), responses(
    (status = 200, body = Branding), (status = 401, body = ErrorBody)))]
pub async fn get(State(s): State<AppState>, user: AuthUser) -> Result<Json<Branding>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(branding::get(&mut tx).await?))
}

/// Replaces the identity fields and sets or clears the legal text of the listed document types. Needs `branding.write`.
#[utoipa::path(put, path = "/branding", operation_id = "put_branding", security(("bearer" = [])), request_body = BrandingInput, responses(
    (status = 200, body = Branding), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<BrandingInput>,
) -> Result<Json<Branding>, ApiError> {
    user.authorize(&s, &rid.0, "branding.write", Scope::Tenant, "branding.put")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = branding::put(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok(Json(out))
}

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// The logo image. Any signed-in user. 404 when none is set.
#[utoipa::path(get, path = "/branding/logo", security(("bearer" = [])), responses(
    (status = 200, content_type = "application/octet-stream", body = Vec<u8>, description = "PNG, JPEG, WebP or SVG"),
    (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_logo(State(s): State<AppState>, user: AuthUser) -> Result<Response, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let (kind, bytes) = branding::logo(&mut tx).await?;
    // nosniff and a sandboxing policy keep an SVG inert even if someone opens the URL directly.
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
                HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; sandbox"),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// Sets the logo from the raw request body (at most 512 KB). The type is read from the bytes, not the header.
/// 422 for a wrong type, an empty or oversized file, or an SVG with scripts. Needs `branding.write`.
#[utoipa::path(put, path = "/branding/logo", security(("bearer" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream"), responses(
    (status = 200, body = Branding), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_logo(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    body: Bytes,
) -> Result<Json<Branding>, ApiError> {
    user.authorize(&s, &rid.0, "branding.write", Scope::Tenant, "branding.logo")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = branding::set_logo(&mut tx, &actor(&user, &rid), &body).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Removes the logo. 404 when there is none. Needs `branding.write`.
#[utoipa::path(delete, path = "/branding/logo", security(("bearer" = [])), responses(
    (status = 200, body = Branding), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn delete_logo(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<Branding>, ApiError> {
    user.authorize(&s, &rid.0, "branding.write", Scope::Tenant, "branding.logo")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = branding::remove_logo(&mut tx, &actor(&user, &rid)).await?;
    tx.commit().await?;
    Ok(Json(out))
}
