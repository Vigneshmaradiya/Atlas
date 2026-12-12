//! HTTP layer for CSV data import (ADR 0033). Needs `import.run` plus the entity's own write permission.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_data_exchange::imports::Kind;
use atlas_errors::ApiError;
use atlas_master_data::imports::{self, ImportRecord, ImportReport, ImportRequest, Importer};
use axum::{extract::State, Extension, Json};

const ENTITY: &str = "One of `suppliers`, `products`, `customers`, `unit-conversions`, `accounts`, `cost-centres`, `opening-stock`, `boms`, `opening-balances`.";

/// Dry run: checks every row against the real create rules and reports per-row errors. Writes nothing. Needs `import.run`
/// and the entity's write permission.
#[utoipa::path(post, path = "/imports/{entity}/validate", operation_id = "validate_import", security(("bearer" = [])),
    request_body = ImportRequest, params(("entity" = String, Path, description = ENTITY)), responses(
    (status = 200, body = ImportReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn validate(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(entity): ApiPath<String>,
    ApiJson(body): ApiJson<ImportRequest>,
) -> Result<Json<ImportReport>, ApiError> {
    let e = Kind::parse(&entity)?;
    user.require("import.run", Scope::Tenant)?;
    user.require(Importer::permission(&e), Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    // An import is one long, legitimate transaction (up to 5000 rows): exempt from the statement timeout (ADR 0050).
    atlas_database::no_statement_timeout(&mut tx).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let r = imports::validate(&mut tx, &actor, e, &body).await?;
    tx.rollback().await?; // a dry run never keeps anything
    Ok(Json(r))
}

/// Writes every row in one transaction through the normal create rules, or none of them. When any row fails the response
/// has `committed: false` and lists the issues. Needs `import.run` and the entity's write permission.
#[utoipa::path(post, path = "/imports/{entity}", operation_id = "run_import", security(("bearer" = [])),
    request_body = ImportRequest, params(("entity" = String, Path, description = ENTITY)), responses(
    (status = 200, body = ImportReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn run(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(entity): ApiPath<String>,
    ApiJson(body): ApiJson<ImportRequest>,
) -> Result<Json<ImportReport>, ApiError> {
    let e = Kind::parse(&entity)?;
    user.authorize(&s, &rid.0, "import.run", Scope::Tenant, "import.run")
        .await?;
    user.authorize(
        &s,
        &rid.0,
        Importer::permission(&e),
        Scope::Tenant,
        "import.run",
    )
    .await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let mut tx = s.tenant_tx(&user).await?;
    // An import is one long, legitimate transaction (up to 5000 rows): exempt from the statement timeout (ADR 0050).
    atlas_database::no_statement_timeout(&mut tx).await?;
    let mut r = imports::commit(&mut tx, &actor, e, &body).await?;
    if r.committed {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
        let mut tx = s.tenant_tx(&user).await?;
        r.import_id = Some(imports::record_rejected(&mut tx, &actor, e, &body, &r).await?);
        tx.commit().await?;
    }
    Ok(Json(r))
}

/// The last 50 imports, newest first. Needs `import.run`.
#[utoipa::path(get, path = "/imports", operation_id = "list_imports", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ImportRecord>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ImportRecord>>, ApiError> {
    user.require("import.run", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(imports::history(&mut tx).await?))
}
