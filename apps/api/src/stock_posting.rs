//! HTTP layer for stock valuation and the posting engine (ADR 0018). The rules live in `atlas_finance::stock_posting`.
//! Atlas makes no compliance claim for any country's accounting rules.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_finance::stock_posting::{
    DocumentJournal, PostingRule, RuleDefaults, RulesInput, ValuationParams, ValuationReport,
};
use axum::{extract::State, Extension, Json};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CompanyQuery {
    pub company_id: Uuid,
}

/// The company's posting rules (stock event to debit and credit account). An empty list means stock posts no journal.
/// Needs `posting_rule.read`.
#[utoipa::path(get, path = "/posting-rules", operation_id = "list_posting_rules", security(("bearer" = [])), params(CompanyQuery), responses(
    (status = 200, body = Vec<PostingRule>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_rules(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<CompanyQuery>,
) -> Result<Json<Vec<PostingRule>>, ApiError> {
    user.require("posting_rule.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::stock_posting::list_rules(&mut tx, q.company_id).await?,
    ))
}

/// Suggested rules from the starter chart accounts (1300, 5100) and the GRNI account of the finance settings. Saves nothing.
/// Needs `posting_rule.read`.
#[utoipa::path(get, path = "/posting-rules/defaults", operation_id = "get_posting_rule_defaults", security(("bearer" = [])), params(CompanyQuery), responses(
    (status = 200, body = RuleDefaults), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn rule_defaults(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<CompanyQuery>,
) -> Result<Json<RuleDefaults>, ApiError> {
    user.require("posting_rule.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::stock_posting::defaults(&mut tx, q.company_id).await?,
    ))
}

/// Replaces the company's posting rules; kinds left out are switched off. 409 when the goods receipt rule does not credit the
/// GRNI account of the finance settings; 422 for accounts of another company, inactive, header or cost-centre-bound ones.
/// Needs `posting_rule.write`.
#[utoipa::path(put, path = "/posting-rules", operation_id = "put_posting_rules", security(("bearer" = [])), request_body = RulesInput, responses(
    (status = 200, body = Vec<PostingRule>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_rules(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<RulesInput>,
) -> Result<Json<Vec<PostingRule>>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "posting_rule.write",
        Scope::Tenant,
        "posting_rule.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let rules = atlas_finance::stock_posting::put_rules(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(rules))
}

/// Stock value per company, warehouse and product (moving average), the total, and per company the ledger balance of the
/// inventory account against stock value. Needs `valuation.read`.
#[utoipa::path(get, path = "/stock-valuation", operation_id = "get_stock_valuation", security(("bearer" = [])), params(ValuationParams), responses(
    (status = 200, body = ValuationReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn valuation(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ValuationParams>,
) -> Result<Json<ValuationReport>, ApiError> {
    user.require("valuation.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::stock_posting::valuation_report(&mut tx, &p).await?,
    ))
}

/// Journal entries a stock document produced: `source_type` is goods_receipt, delivery, production_completion or stock_count.
/// Empty when posting was off. Needs `finance.read`.
#[utoipa::path(get, path = "/stock-documents/{source_type}/{id}/journals", operation_id = "list_stock_document_journals", security(("bearer" = [])),
    params(("source_type" = String, Path, description = "goods_receipt, delivery, production_completion or stock_count"), ("id" = Uuid, Path, description = "Document id")), responses(
    (status = 200, body = Vec<DocumentJournal>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn document_journals(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath((source_type, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<Vec<DocumentJournal>>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::stock_posting::document_journals(&mut tx, &source_type, id).await?,
    ))
}
