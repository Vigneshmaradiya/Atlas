//! HTTP layer for the tax engine (ADR 0020). The rules live in `atlas_tax`; tax on documents is computed inside the
//! document endpoints (purchase orders, quotations, orders, invoices). Atlas makes no compliance claim for any country.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_tax::report::{DocumentParams, ReportParams, TaxDocumentRow, TaxSummary};
use atlas_tax::{
    Exemption, ExemptionInput, Preset, ProductDefaults, ProductDefaultsInput, TaxCode,
    TaxCodeAccount, TaxCodeAccountInput, TaxCodeInput, TaxCodePatch, TaxGroup, TaxGroupInput,
    TaxGroupPatch, TaxSettings, TaxSettingsInput,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

macro_rules! write_perm {
    ($s:expr, $user:expr, $rid:expr, $action:expr) => {
        $user
            .authorize($s, &$rid.0, "tax_code.write", Scope::Tenant, $action)
            .await?
    };
}

#[derive(Serialize, ToSchema)]
pub struct PresetLoad {
    /// How many codes were created; codes that already existed are left alone.
    pub created: u32,
}

/// The tax settings (rounding mode; default `line`). Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/settings", operation_id = "get_tax_settings", security(("bearer" = [])), responses(
    (status = 200, body = TaxSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<TaxSettings>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::get_settings(&mut tx).await?))
}

/// Sets the rounding mode for tax on every document (`line` or `document`, always half-up). Needs `tax_code.write`.
#[utoipa::path(put, path = "/tax/settings", operation_id = "put_tax_settings", security(("bearer" = [])), request_body = TaxSettingsInput, responses(
    (status = 200, body = TaxSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<TaxSettingsInput>,
) -> Result<Json<TaxSettings>, ApiError> {
    write_perm!(&s, user, rid, "tax_settings.update");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::set_settings(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// Every tax code. Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/codes", operation_id = "list_tax_codes", security(("bearer" = [])), responses(
    (status = 200, body = Vec<TaxCode>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_codes(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<TaxCode>>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::list_codes(&mut tx).await?))
}

/// Creates a tax code. Needs `tax_code.write`.
#[utoipa::path(post, path = "/tax/codes", operation_id = "create_tax_code", security(("bearer" = [])), request_body = TaxCodeInput, responses(
    (status = 201, body = TaxCode), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_code(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<TaxCodeInput>,
) -> Result<(StatusCode, Json<TaxCode>), ApiError> {
    write_perm!(&s, user, rid, "tax_code.create");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::create_code(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}

/// Edits a tax code. Posted documents keep the rate they used. Needs `tax_code.write`.
#[utoipa::path(patch, path = "/tax/codes/{id}", operation_id = "update_tax_code", security(("bearer" = [])), request_body = TaxCodePatch,
    params(("id" = Uuid, Path, description = "Tax code id")), responses(
    (status = 200, body = TaxCode), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_code(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<TaxCodePatch>,
) -> Result<Json<TaxCode>, ApiError> {
    write_perm!(&s, user, rid, "tax_code.update");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::update_code(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// The account each code posts to, per company. Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/code-accounts", operation_id = "list_tax_code_accounts", security(("bearer" = [])), responses(
    (status = 200, body = Vec<TaxCodeAccount>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_code_accounts(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<TaxCodeAccount>>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::list_code_accounts(&mut tx).await?))
}

/// Maps a code to a tax account of one company: a liability account for an output code, an asset account for an input
/// code. Needs `tax_code.write`.
#[utoipa::path(put, path = "/tax/codes/{id}/account", operation_id = "set_tax_code_account", security(("bearer" = [])), request_body = TaxCodeAccountInput,
    params(("id" = Uuid, Path, description = "Tax code id")), responses(
    (status = 200, body = TaxCodeAccount), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_code_account(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<TaxCodeAccountInput>,
) -> Result<Json<TaxCodeAccount>, ApiError> {
    write_perm!(&s, user, rid, "tax_code.account");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::set_code_account(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// Every tax group with its codes. Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/groups", operation_id = "list_tax_groups", security(("bearer" = [])), responses(
    (status = 200, body = Vec<TaxGroup>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_groups(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<TaxGroup>>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::list_groups(&mut tx).await?))
}

/// Creates a group of codes, additive or compounding. Needs `tax_code.write`.
#[utoipa::path(post, path = "/tax/groups", operation_id = "create_tax_group", security(("bearer" = [])), request_body = TaxGroupInput, responses(
    (status = 201, body = TaxGroup), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_group(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<TaxGroupInput>,
) -> Result<(StatusCode, Json<TaxGroup>), ApiError> {
    write_perm!(&s, user, rid, "tax_group.create");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::create_group(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}

/// Renames or deactivates a group. Needs `tax_code.write`.
#[utoipa::path(patch, path = "/tax/groups/{id}", operation_id = "update_tax_group", security(("bearer" = [])), request_body = TaxGroupPatch,
    params(("id" = Uuid, Path, description = "Tax group id")), responses(
    (status = 200, body = TaxGroup), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_group(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<TaxGroupPatch>,
) -> Result<Json<TaxGroup>, ApiError> {
    write_perm!(&s, user, rid, "tax_group.update");
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_tax::update_group(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// The illustrative presets (not legal advice). Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/presets", operation_id = "list_tax_presets", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Preset>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_presets(user: AuthUser) -> Result<Json<Vec<Preset>>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    Ok(Json(atlas_tax::PRESETS.into()))
}

/// Loads the illustrative presets as ordinary codes (one output and one input each). Nothing existing is changed.
/// Needs `tax_code.write`.
#[utoipa::path(post, path = "/tax/presets/load", operation_id = "load_tax_presets", security(("bearer" = [])), responses(
    (status = 200, body = PresetLoad), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn load_presets(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<PresetLoad>, ApiError> {
    write_perm!(&s, user, rid, "tax_preset.load");
    let mut tx = s.tenant_tx(&user).await?;
    let created = atlas_tax::load_presets(&mut tx, &actor(&user, &rid)).await?;
    tx.commit().await?;
    Ok(Json(PresetLoad { created }))
}

/// A customer's or supplier's tax exemption. `party` is `customer` or `supplier`. Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/exemptions/{party}/{id}", operation_id = "get_tax_exemption", security(("bearer" = [])),
    params(("party" = String, Path, description = "customer or supplier"), ("id" = Uuid, Path, description = "Party id")), responses(
    (status = 200, body = Exemption), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_exemption(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath((party, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<Exemption>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::get_exemption(&mut tx, &party, id).await?))
}

/// Flags a customer or supplier as tax exempt (with a reason) or clears it; their documents then carry no tax.
/// Needs `tax_code.write`.
#[utoipa::path(put, path = "/tax/exemptions/{party}/{id}", operation_id = "set_tax_exemption", security(("bearer" = [])), request_body = ExemptionInput,
    params(("party" = String, Path, description = "customer or supplier"), ("id" = Uuid, Path, description = "Party id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_exemption(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath((party, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<ExemptionInput>,
) -> Result<StatusCode, ApiError> {
    write_perm!(&s, user, rid, "tax_exemption.set");
    let mut tx = s.tenant_tx(&user).await?;
    atlas_tax::set_exemption(&mut tx, &actor(&user, &rid), &party, id, body).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A product's default tax codes. Needs `tax_code.read`.
#[utoipa::path(get, path = "/tax/product-defaults/{id}", operation_id = "get_tax_product_defaults", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Product id")), responses(
    (status = 200, body = ProductDefaults), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_product_defaults(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ProductDefaults>, ApiError> {
    user.require("tax_code.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::get_product_defaults(&mut tx, id).await?))
}

/// Sets a product's default output and input tax codes (used by lines that name no tax). Needs `tax_code.write`.
#[utoipa::path(put, path = "/tax/product-defaults/{id}", operation_id = "set_tax_product_defaults", security(("bearer" = [])), request_body = ProductDefaultsInput,
    params(("id" = Uuid, Path, description = "Product id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_product_defaults(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ProductDefaultsInput>,
) -> Result<StatusCode, ApiError> {
    write_perm!(&s, user, rid, "tax_product_defaults.set");
    let mut tx = s.tenant_tx(&user).await?;
    atlas_tax::set_product_defaults(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The tax summary for a date range: output tax, input tax and net payable per code, from posted invoices (a reversed
/// invoice also counts negatively at its reversal date). Needs `tax_report.read`.
#[utoipa::path(get, path = "/tax/summary", operation_id = "tax_summary", security(("bearer" = [])), params(ReportParams), responses(
    (status = 200, body = TaxSummary), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn summary(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<ReportParams>,
) -> Result<Json<TaxSummary>, ApiError> {
    user.require("tax_report.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::report::summary(&mut tx, &q).await?))
}

/// The documents behind a summary line (at most 500). Needs `tax_report.read`.
#[utoipa::path(get, path = "/tax/summary/documents", operation_id = "tax_summary_documents", security(("bearer" = [])), params(DocumentParams), responses(
    (status = 200, body = Vec<TaxDocumentRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn summary_documents(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<DocumentParams>,
) -> Result<Json<Vec<TaxDocumentRow>>, ApiError> {
    user.require("tax_report.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_tax::report::documents(&mut tx, &q).await?))
}
