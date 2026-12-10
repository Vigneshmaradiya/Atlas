//! HTTP layer for Controlling (ADR 0035). The rules live in `atlas_controlling`. No compliance claim.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::finance::CompanyFilter;
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_controlling::{
    Budget, BudgetFilter, BudgetHeader, BudgetInput, CostCentre, CostCentreInput, CostCentreReport,
    CostCentreUpdate, ReportParams, VarianceParams, VarianceRow,
};
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// Cost centres of one company or all, ordered by code. Needs `cost_centre.read`.
#[utoipa::path(get, path = "/cost-centres", operation_id = "list_cost_centres", security(("bearer" = [])), params(CompanyFilter), responses(
    (status = 200, body = Vec<CostCentre>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_cost_centres(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<CompanyFilter>,
) -> Result<Json<Vec<CostCentre>>, ApiError> {
    user.require("cost_centre.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_controlling::list_cost_centres(&mut tx, f.company_id).await?,
    ))
}

/// Adds a cost centre. A parent must be a cost centre of the same company. Needs `cost_centre.write`.
#[utoipa::path(post, path = "/cost-centres", operation_id = "create_cost_centre", security(("bearer" = [])), request_body = CostCentreInput, responses(
    (status = 201, body = CostCentre), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_cost_centre(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<CostCentreInput>,
) -> Result<(StatusCode, Json<CostCentre>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "cost_centre.write",
        Scope::Tenant,
        "cost_centre.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let cc = atlas_controlling::create_cost_centre(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(cc)))
}

/// Replaces name, parent, responsible user and active flag. A move that would make a cost centre its own ancestor is 422. Needs `cost_centre.write`.
#[utoipa::path(put, path = "/cost-centres/{id}", operation_id = "update_cost_centre", security(("bearer" = [])), request_body = CostCentreUpdate,
    params(("id" = Uuid, Path, description = "Cost centre id")), responses(
    (status = 200, body = CostCentre), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_cost_centre(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CostCentreUpdate>,
) -> Result<Json<CostCentre>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "cost_centre.write",
        Scope::Tenant,
        "cost_centre.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let cc = atlas_controlling::update_cost_centre(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(cc))
}

/// Posted actuals per cost centre and account with a hierarchy roll-up. Needs `cost_centre.read`.
#[utoipa::path(get, path = "/cost-centre-report", operation_id = "get_cost_centre_report", security(("bearer" = [])), params(ReportParams), responses(
    (status = 200, body = CostCentreReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn cost_centre_report(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ReportParams>,
) -> Result<Json<CostCentreReport>, ApiError> {
    user.require("cost_centre.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_controlling::cost_centre_report(&mut tx, &p).await?,
    ))
}

/// Budget versions, newest year first. Needs `budget.read`.
#[utoipa::path(get, path = "/budgets", operation_id = "list_budgets", security(("bearer" = [])), params(BudgetFilter), responses(
    (status = 200, body = Vec<BudgetHeader>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_budgets(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<BudgetFilter>,
) -> Result<Json<Vec<BudgetHeader>>, ApiError> {
    user.require("budget.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_controlling::list_budgets(&mut tx, &f).await?))
}

/// One budget version with its lines. Needs `budget.read`.
#[utoipa::path(get, path = "/budgets/{id}", operation_id = "get_budget", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Budget id")), responses(
    (status = 200, body = Budget), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_budget(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Budget>, ApiError> {
    user.require("budget.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_controlling::get_budget(&mut tx, id).await?))
}

/// Writes the next version of a budget; earlier versions stay. Needs `budget.write`.
#[utoipa::path(post, path = "/budgets", operation_id = "create_budget", security(("bearer" = [])), request_body = BudgetInput, responses(
    (status = 201, body = Budget), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_budget(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<BudgetInput>,
) -> Result<(StatusCode, Json<Budget>), ApiError> {
    user.authorize(&s, &rid.0, "budget.write", Scope::Tenant, "budget.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let b = atlas_controlling::create_budget(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(b)))
}

/// Current budget versions of a year against posted actuals. Needs `budget.read`.
#[utoipa::path(get, path = "/budget-variance", operation_id = "get_budget_variance", security(("bearer" = [])), params(VarianceParams), responses(
    (status = 200, body = Vec<VarianceRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn budget_variance(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<VarianceParams>,
) -> Result<Json<Vec<VarianceRow>>, ApiError> {
    user.require("budget.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_controlling::variance_report(&mut tx, &p).await?))
}
