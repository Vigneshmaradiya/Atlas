//! HTTP layer for the notifications centre (ADR 0039). Notifications belong to their recipient: every handler passes
//! the caller's own id, so no permission is needed and nobody can read or mark another person's.
use crate::auth::{AppState, AuthUser};
use crate::extract::{ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_notifications::{ListParams, Page};
use axum::{extract::State, http::StatusCode, Json};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

/// The caller's notifications, newest first, with the unread count. Optional `unread=true` and paging.
#[utoipa::path(get, path = "/notifications", operation_id = "list_notifications", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = Page), (status = 401, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<Page>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_notifications::list(&mut tx, user.user_id, &params).await?,
    ))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UnreadCount {
    pub unread: i64,
}

/// How many of the caller's notifications are unread (the number on the bell).
#[utoipa::path(get, path = "/notifications/unread-count", operation_id = "notifications_unread_count", security(("bearer" = [])), responses(
    (status = 200, body = UnreadCount), (status = 401, body = ErrorBody)))]
pub async fn unread_count(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<UnreadCount>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(UnreadCount {
        unread: atlas_notifications::unread_count(&mut tx, user.user_id).await?,
    }))
}

/// Marks one of the caller's notifications read. 404 for anyone else's.
#[utoipa::path(post, path = "/notifications/{id}/read", operation_id = "mark_notification_read", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Notification id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn mark_read(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    atlas_notifications::mark_read(&mut tx, user.user_id, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Marks all of the caller's notifications read.
#[utoipa::path(post, path = "/notifications/read-all", operation_id = "mark_all_notifications_read", security(("bearer" = [])), responses(
    (status = 204), (status = 401, body = ErrorBody)))]
pub async fn mark_all_read(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    atlas_notifications::mark_all_read(&mut tx, user.user_id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
