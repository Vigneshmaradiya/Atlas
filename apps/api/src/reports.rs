//! HTTP layer for the reporting layer (ADR 0045). The engine and the dataset catalogue live in
//! `atlas_administration::reports`; permissions are checked there against the caller's permission set.
use crate::auth::{AppState, AuthUser, RequestId};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_administration::reports::{Catalogue, ReportRequest, ReportResult};
use atlas_administration::saved_reports::{SavedReport, SavedReportInput};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// The datasets the caller may report on, with their dimensions, measures and filters, and prebuilt example reports. Needs `report.read`.
#[utoipa::path(get, path = "/reports/datasets", operation_id = "report_datasets", security(("bearer" = [])), responses(
    (status = 200, body = Catalogue), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn datasets(user: AuthUser) -> Result<Json<Catalogue>, ApiError> {
    Ok(Json(atlas_administration::reports::catalogue(
        &user.permissions,
    )?))
}

/// Runs a report over one dataset. Needs `report.read` and the dataset's own read permission. Nothing is written.
#[utoipa::path(post, path = "/reports/run", operation_id = "run_report", security(("bearer" = [])), request_body = ReportRequest, responses(
    (status = 200, body = ReportResult), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn run(
    State(s): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<ReportRequest>,
) -> Result<Json<ReportResult>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    // The transaction is dropped (rolled back): a report never writes.
    Ok(Json(
        atlas_administration::reports::run(&mut tx, &user.permissions, &body).await?,
    ))
}

/// The caller's own saved reports and everyone's shared ones. Needs `report.read`.
#[utoipa::path(get, path = "/saved-reports", operation_id = "list_saved_reports", security(("bearer" = [])), responses(
    (status = 200, body = Vec<SavedReport>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<SavedReport>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::saved_reports::list(&mut tx, &user.permissions, user.user_id).await?,
    ))
}

/// Saves a new report. Needs `report.write` and the dataset's read permission. A name is unique per owner (409).
#[utoipa::path(post, path = "/saved-reports", operation_id = "create_saved_report", security(("bearer" = [])), request_body = SavedReportInput, responses(
    (status = 200, body = SavedReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<SavedReportInput>,
) -> Result<Json<SavedReport>, ApiError> {
    save(s, user, rid, None, body).await
}

/// Replaces one of the caller's own reports (name, definition, chart, sharing). 404 for anyone else's.
#[utoipa::path(put, path = "/saved-reports/{id}", operation_id = "update_saved_report", security(("bearer" = [])), request_body = SavedReportInput,
    params(("id" = Uuid, Path, description = "Saved report id")), responses(
    (status = 200, body = SavedReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<SavedReportInput>,
) -> Result<Json<SavedReport>, ApiError> {
    save(s, user, rid, Some(id), body).await
}

async fn save(
    s: AppState,
    user: AuthUser,
    rid: RequestId,
    id: Option<Uuid>,
    body: SavedReportInput,
) -> Result<Json<SavedReport>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let r = atlas_administration::saved_reports::save(&mut tx, &actor, &user.permissions, id, body)
        .await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Deletes one of the caller's own reports. 404 for anyone else's.
#[utoipa::path(delete, path = "/saved-reports/{id}", operation_id = "delete_saved_report", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Saved report id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn delete(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::saved_reports::delete(&mut tx, &actor, &user.permissions, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Pins a report to the caller's Home (their own or a shared one). Needs `report.read`.
#[utoipa::path(put, path = "/saved-reports/{id}/pin", operation_id = "pin_saved_report", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Saved report id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn pin(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    set_pin(s, user, id, true).await
}

/// Removes the report from the caller's Home.
#[utoipa::path(delete, path = "/saved-reports/{id}/pin", operation_id = "unpin_saved_report", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Saved report id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn unpin(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    set_pin(s, user, id, false).await
}

async fn set_pin(s: AppState, user: AuthUser, id: Uuid, on: bool) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    atlas_administration::saved_reports::pin(&mut tx, &user.permissions, user.user_id, id, on)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
