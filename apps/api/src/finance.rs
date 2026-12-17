//! HTTP layer for the finance foundation (ADR 0024). The rules live in `atlas_finance`. Atlas makes no compliance
//! claim for any country's accounting rules.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_finance::fiscal::{FiscalYear, FiscalYearInput, FiscalYears};
use atlas_finance::journal::{Entry, EntryInput, EntryPage, ListParams, ReverseInput};
use atlas_finance::statements::{
    AccountLines, AccountLinesParams, BalanceSheet, BalanceSheetParams, CashFlow, CashFlowParams,
    ProfitLoss, ProfitLossParams,
};
use atlas_finance::{
    Account, AccountInput, AccountPatch, Period, PeriodInput, TrialBalance, TrialBalanceParams,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CompanyFilter {
    /// Only this company's records.
    pub company_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
pub struct TemplateInput {
    pub company_id: Uuid,
}

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// Accounts of one company or all, ordered by code. Needs `finance.read`.
#[utoipa::path(get, path = "/accounts", operation_id = "list_accounts", security(("bearer" = [])), params(CompanyFilter), responses(
    (status = 200, body = Vec<Account>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_accounts(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<CompanyFilter>,
) -> Result<Json<Vec<Account>>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::list_accounts(&mut tx, f.company_id).await?,
    ))
}

/// Adds an account. A parent must be a header account of the same company. Needs `account.write`.
#[utoipa::path(post, path = "/accounts", operation_id = "create_account", security(("bearer" = [])), request_body = AccountInput, responses(
    (status = 201, body = Account), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_account(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<AccountInput>,
) -> Result<(StatusCode, Json<Account>), ApiError> {
    user.authorize(&s, &rid.0, "account.write", Scope::Tenant, "account.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let a = atlas_finance::create_account(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(a)))
}

/// Renames or deactivates an account. Code and type never change. Needs `account.write`.
#[utoipa::path(patch, path = "/accounts/{id}", operation_id = "update_account", security(("bearer" = [])), request_body = AccountPatch,
    params(("id" = Uuid, Path, description = "Account id")), responses(
    (status = 200, body = Account), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_account(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<AccountPatch>,
) -> Result<Json<Account>, ApiError> {
    user.authorize(&s, &rid.0, "account.write", Scope::Tenant, "account.update")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let a = atlas_finance::update_account(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(a))
}

/// Gives a company with no accounts the small generic starter chart (not a statutory chart). 409 when it has accounts. Needs `account.write`.
#[utoipa::path(post, path = "/accounts/template", operation_id = "apply_account_template", security(("bearer" = [])), request_body = TemplateInput, responses(
    (status = 201, body = Vec<Account>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn apply_template(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<TemplateInput>,
) -> Result<(StatusCode, Json<Vec<Account>>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "account.write",
        Scope::Tenant,
        "account.template",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let a = atlas_finance::apply_template(&mut tx, &actor(&user, &rid), body.company_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(a)))
}

/// Fiscal periods of one company or all, oldest first. Needs `finance.read`.
#[utoipa::path(get, path = "/fiscal-periods", operation_id = "list_fiscal_periods", security(("bearer" = [])), params(CompanyFilter), responses(
    (status = 200, body = Vec<Period>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_periods(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<CompanyFilter>,
) -> Result<Json<Vec<Period>>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::list_periods(&mut tx, f.company_id).await?,
    ))
}

/// Adds an open period. 409 when it overlaps another of the company. Needs `period.close`.
#[utoipa::path(post, path = "/fiscal-periods", operation_id = "create_fiscal_period", security(("bearer" = [])), request_body = PeriodInput, responses(
    (status = 201, body = Period), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_period(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<PeriodInput>,
) -> Result<(StatusCode, Json<Period>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.close",
        Scope::Tenant,
        "fiscal_period.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_finance::create_period(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(p)))
}

/// Closes a period: nothing more can be posted into it. Needs `period.close`.
#[utoipa::path(post, path = "/fiscal-periods/{id}/close", operation_id = "close_fiscal_period", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Period id")), responses(
    (status = 200, body = Period), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn close_period(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Period>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.close",
        Scope::Tenant,
        "fiscal_period.close",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_finance::close_period(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

/// Reopens a closed period. A privileged, audited action. Needs `period.reopen`.
#[utoipa::path(post, path = "/fiscal-periods/{id}/reopen", operation_id = "reopen_fiscal_period", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Period id")), responses(
    (status = 200, body = Period), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn reopen_period(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Period>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.reopen",
        Scope::Tenant,
        "fiscal_period.reopen",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_finance::reopen_period(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

/// Journal entries, newest first, with optional company and status filters and paging. Needs `finance.read`.
#[utoipa::path(get, path = "/journal-entries", operation_id = "list_journal_entries", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = EntryPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_entries(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ListParams>,
) -> Result<Json<EntryPage>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::journal::list(&mut tx, &p).await?))
}

/// One entry with its lines. Needs `finance.read`.
#[utoipa::path(get, path = "/journal-entries/{id}", operation_id = "get_journal_entry", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Entry id")), responses(
    (status = 200, body = Entry), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_entry(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Entry>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::journal::get(&mut tx, id).await?))
}

/// Writes a draft entry. Debits must equal credits; header and inactive accounts are refused (422). Needs `journal.write`.
#[utoipa::path(post, path = "/journal-entries", operation_id = "create_journal_entry", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = EntryInput, responses(
    (status = 201, body = Entry), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_entry(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<EntryInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "journal.write",
        Scope::Tenant,
        "journal_entry.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let e = atlas_finance::journal::create(&mut tx, &actor(&user, &rid), body).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &e).await?;
    tx.commit().await?;
    Ok(res)
}

/// Posts a draft. 409 when the caller created it, when no open fiscal period covers its date, or when it is already posted. Needs `journal.post`.
#[utoipa::path(post, path = "/journal-entries/{id}/post", operation_id = "post_journal_entry", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Entry id")), responses(
    (status = 200, body = Entry), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn post_entry(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Entry>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "journal.post",
        Scope::Tenant,
        "journal_entry.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let e = atlas_finance::journal::post(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(e))
}

/// Writes a draft reversing entry (debits and credits swapped) linked to a posted entry. It is posted like any entry,
/// into the period covering its date, never into a closed one. Needs `journal.write`.
#[utoipa::path(post, path = "/journal-entries/{id}/reverse", operation_id = "reverse_journal_entry", security(("bearer" = [])), request_body = ReverseInput,
    params(("id" = Uuid, Path, description = "Entry id")), responses(
    (status = 201, body = Entry), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reverse_entry(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReverseInput>,
) -> Result<(StatusCode, Json<Entry>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "journal.write",
        Scope::Tenant,
        "journal_entry.reverse",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let e = atlas_finance::journal::reverse(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(e)))
}

/// Sum of posted lines per account and currency for a company and date range. Needs `finance.read`.
#[utoipa::path(get, path = "/trial-balance", operation_id = "get_trial_balance", security(("bearer" = [])), params(TrialBalanceParams), responses(
    (status = 200, body = TrialBalance), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn trial_balance(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<TrialBalanceParams>,
) -> Result<Json<TrialBalance>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::trial_balance(&mut tx, &p).await?))
}

/// Fiscal years of one company or all, oldest first, with warnings (for example a gap between two years). Needs `finance.read`.
#[utoipa::path(get, path = "/fiscal-years", operation_id = "list_fiscal_years", security(("bearer" = [])), params(CompanyFilter), responses(
    (status = 200, body = FiscalYears), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_years(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<CompanyFilter>,
) -> Result<Json<FiscalYears>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::fiscal::list_years(&mut tx, f.company_id).await?,
    ))
}

/// Adds an open fiscal year (ADR 0056). Start defaults to the day after the company's latest year; end to a year later.
/// 409 when it overlaps another year of the company or the label is taken. Needs `period.close`.
#[utoipa::path(post, path = "/fiscal-years", operation_id = "create_fiscal_year", security(("bearer" = [])), request_body = FiscalYearInput, responses(
    (status = 201, body = FiscalYear), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_year(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<FiscalYearInput>,
) -> Result<(StatusCode, Json<FiscalYear>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.close",
        Scope::Tenant,
        "fiscal_year.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let y = atlas_finance::fiscal::create_year(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(y)))
}

/// Closes a fiscal year: nothing more can be posted into it. 409 while any period inside it is open. Needs `period.close`.
#[utoipa::path(post, path = "/fiscal-years/{id}/close", operation_id = "close_fiscal_year", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Fiscal year id")), responses(
    (status = 200, body = FiscalYear), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn close_year(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<FiscalYear>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.close",
        Scope::Tenant,
        "fiscal_year.close",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let y = atlas_finance::fiscal::close_year(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(y))
}

/// Reopens a closed fiscal year. A privileged, audited action. Needs `period.reopen`.
#[utoipa::path(post, path = "/fiscal-years/{id}/reopen", operation_id = "reopen_fiscal_year", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Fiscal year id")), responses(
    (status = 200, body = FiscalYear), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn reopen_year(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<FiscalYear>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "period.reopen",
        Scope::Tenant,
        "fiscal_year.reopen",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let y = atlas_finance::fiscal::reopen_year(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(y))
}

/// Profit and loss for a period and an optional comparison period: posted base-currency lines of income and expense accounts. Needs `finance.read`.
#[utoipa::path(get, path = "/profit-loss", operation_id = "get_profit_loss", security(("bearer" = [])), params(ProfitLossParams), responses(
    (status = 200, body = ProfitLoss), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn profit_loss(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ProfitLossParams>,
) -> Result<Json<ProfitLoss>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::statements::profit_loss(&mut tx, &p).await?,
    ))
}

/// Balance sheet as of a date (and an optional comparison date), with the result so far in equity and a check line. Needs `finance.read`.
#[utoipa::path(get, path = "/balance-sheet", operation_id = "get_balance_sheet", security(("bearer" = [])), params(BalanceSheetParams), responses(
    (status = 200, body = BalanceSheet), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn balance_sheet(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<BalanceSheetParams>,
) -> Result<Json<BalanceSheet>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::statements::balance_sheet(&mut tx, &p).await?,
    ))
}

/// Cash flow statement (indirect method) for a period and an optional comparison period, with a check that opening cash plus the net movement equals closing cash. Needs `finance.read`.
#[utoipa::path(get, path = "/cash-flow", operation_id = "get_cash_flow", security(("bearer" = [])), params(CashFlowParams), responses(
    (status = 200, body = CashFlow), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn cash_flow(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<CashFlowParams>,
) -> Result<Json<CashFlow>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::statements::cash_flow(&mut tx, &p).await?,
    ))
}

/// Posted lines of one account in a date range with a running balance (the drill-down of both statements). Needs `finance.read`.
#[utoipa::path(get, path = "/account-lines", operation_id = "get_account_lines", security(("bearer" = [])), params(AccountLinesParams), responses(
    (status = 200, body = AccountLines), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn account_lines(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<AccountLinesParams>,
) -> Result<Json<AccountLines>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::statements::account_lines(&mut tx, &p).await?,
    ))
}
