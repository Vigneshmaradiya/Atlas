//! HTTP layer for CSV exports (ADR 0040). Each export needs the same read permission as the list it mirrors.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_data_exchange::exports::{self, Export, ExportInfo, ExportParams};
use atlas_errors::ApiError;
use axum::{
    extract::State,
    http::{header, HeaderValue},
    response::{IntoResponse, Response},
    Extension, Json,
};

/// The exports the signed-in user may run, with what the date filters apply to.
#[utoipa::path(get, path = "/exports", operation_id = "list_exports", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ExportInfo>), (status = 401, body = ErrorBody)))]
pub async fn list(user: AuthUser) -> Json<Vec<ExportInfo>> {
    Json(
        exports::ALL
            .into_iter()
            .filter(|e| user.require(e.permission(), Scope::Tenant).is_ok())
            .map(Export::info)
            .collect(),
    )
}

/// One CSV file (UTF-8 with a byte-order mark). At most 50000 rows: beyond that the request is refused with a message to
/// narrow `from`/`to`. Cells that a spreadsheet would run as a formula are prefixed with an apostrophe. Writes one
/// `export.completed` audit entry. Needs the list's own read permission.
#[utoipa::path(get, path = "/exports/{entity}", operation_id = "run_export", security(("bearer" = [])),
    params(("entity" = String, Path, description = "One of `suppliers`, `customers`, `products`, `purchase-orders`, `sales-orders`, `stock-balances`, `stock-movements`, `journal-lines`, `supplier-invoices`."), ExportParams),
    responses((status = 200, content_type = "text/csv", body = String), (status = 401, body = ErrorBody),
    (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn run(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(entity): ApiPath<String>,
    ApiQuery(p): ApiQuery<ExportParams>,
) -> Result<Response, ApiError> {
    let e = Export::parse(&entity)?;
    user.require(e.permission(), Scope::Tenant)?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let mut tx = s.tenant_tx(&user).await?;
    // A large export is one legitimate long read: exempt from the statement timeout (ADR 0050).
    atlas_database::no_statement_timeout(&mut tx).await?;
    let out = exports::run(&mut tx, &actor, e, p.from, p.to).await?;
    tx.commit().await?;
    let mut res = out.csv.into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{}\"", out.file_name))
            .map_err(ApiError::internal)?,
    );
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[tokio::test]
    async fn the_list_offers_only_exports_the_user_may_read() {
        let user = AuthUser {
            user_id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            permissions: ["supplier.read".to_string(), "stock.read".to_string()].into(),
        };
        let Json(l) = list(user).await;
        let names: Vec<_> = l.iter().map(|e| e.entity).collect();
        assert_eq!(names, ["suppliers", "stock-balances", "stock-movements"]);
    }
}
