mod ai;
mod approvals;
mod audit_chain;
mod audit_cli;
mod auth;
mod branding;
mod control_tower;
mod controlling;
mod counts;
mod currencies;
mod custom_fields;
mod customers;
mod dashboards;
mod demo;
mod email;
mod exports;
mod extract;
mod finance;
mod fx;
mod glossary;
mod hardening;
mod idempotency;
mod imports;
mod inventory;
mod manufacturing;
mod master_data;
mod modules;
mod native_auth;
mod notifications;
mod onboarding;
mod organisation;
mod partners;
mod payables;
mod procurement;
mod receivables;
mod reports;
mod requisitions;
mod reservations;
mod sales;
mod saved_views;
mod signatures;
mod signup;
mod stock_posting;
mod stock_reports;
mod system;
mod tax;
mod transfers;
mod users;
mod webhooks;
mod workflows;
mod workspace;

use auth::{AppState, RequestId};
use axum::{
    extract::Request,
    http::HeaderValue,
    middleware::{self, Next},
    response::Response,
    routing::{get, patch, post, put},
    Json, Router,
};
use std::{sync::Arc, time::Instant};
use tracing::Instrument;
use utoipa::OpenApi;

const REQUEST_ID: &str = "x-request-id";

/// Tags each request with a correlation id (a sane incoming `x-request-id`, else a new
/// UUID), logs one line per request inside that id's span, and echoes the id back.
async fn request_id(req: Request, next: Next) -> Response {
    let id = req
        .headers()
        .get(REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .filter(|v| {
            v.len() <= 64
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut req = req;
    req.extensions_mut().insert(RequestId(id.clone()));
    let (method, path) = (req.method().clone(), req.uri().path().to_owned());
    let span = tracing::info_span!("request", request_id = %id);
    let start = Instant::now();
    let mut res = next.run(req).instrument(span.clone()).await;
    let _enter = span.enter();
    tracing::info!(%method, %path, status = res.status().as_u16(), ms = start.elapsed().as_millis() as u64, "request");
    res.headers_mut().insert(
        REQUEST_ID,
        HeaderValue::from_str(&id).expect("validated id"),
    );
    with_id_in_error_body(res, &id).await
}

/// Puts the request id into the body of every JSON error (`error.request_id`), so a person can quote it from the screen. One
/// place for every producer of an error (handlers, extractors, the timeout and body-limit layers). The bodies are tiny.
async fn with_id_in_error_body(res: Response, id: &str) -> Response {
    let is_json = res
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !(res.status().is_client_error() || res.status().is_server_error()) || !is_json {
        return res;
    }
    use axum::body::HttpBody;
    let (mut parts, body) = res.into_parts();
    // A body that is not known to be small is passed on as it is: never read, never cut.
    if !body.size_hint().upper().is_some_and(|n| n <= 64 * 1024) {
        return Response::from_parts(parts, body);
    }
    let Ok(bytes) = axum::body::to_bytes(body, 64 * 1024).await else {
        return Response::from_parts(parts, axum::body::Body::empty());
    };
    let patched = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|mut v| {
            v.get_mut("error")?
                .as_object_mut()?
                .insert("request_id".into(), id.into());
            serde_json::to_vec(&v).ok()
        })
        .unwrap_or_else(|| bytes.to_vec());
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(patched))
}

#[derive(OpenApi)]
#[openapi(
    info(title = "Atlas ERP API"),
    paths(
        procurement::list, procurement::counts, procurement::get, procurement::create, procurement::update,
        approvals::inbox, approvals::send_back, approvals::progress, approvals::get_policy, approvals::put_policy,
        workflows::list, workflows::publish, workflows::deactivate, workflows::explain, workflows::timeline, workflows::decide,
        currencies::list, currencies::list_rates, currencies::add_rate, currencies::get_rate, currencies::convert,
        currencies::get_settings, currencies::put_settings, currencies::fetch_now, currencies::set_base, currencies::set_document_rate,
        tax::get_settings, tax::put_settings, tax::list_codes, tax::create_code, tax::update_code, tax::list_code_accounts, tax::set_code_account,
        tax::list_groups, tax::create_group, tax::update_group, tax::list_presets, tax::load_presets, tax::get_exemption, tax::set_exemption,
        tax::get_product_defaults, tax::set_product_defaults, tax::summary, tax::summary_documents,
        partners::list_links, partners::invite, partners::revoke, partners::preview, partners::decline, partners::accept,
        partners::send_order, partners::order_partner, partners::list_incoming, partners::get_incoming, partners::confirm,
        partners::reject, partners::ship, partners::invoice,
        procurement::approve, procurement::cancel, procurement::list_receipts, procurement::receive, procurement::reverse_receipt,
        inventory::balances, inventory::movements, stock_reports::ledger, stock_reports::overview, inventory::low_stock, inventory::list_reorder_levels, inventory::set_reorder_level,
        system::health, system::livez, system::readyz, system::version, system::me, system::update_profile,
        native_auth::login, native_auth::refresh, native_auth::logout, native_auth::logout_all,
        native_auth::sessions, native_auth::change_password, native_auth::mfa_status, native_auth::mfa_enrol, native_auth::mfa_confirm, native_auth::mfa_disable, native_auth::forgot_password, native_auth::reset_password,
        demo::try_demo, signup::config, signup::slug_available, signup::signup, signup::by_host, signup::logo, signup::join, signup::allowed,
        signup::get, signup::update, signup::add_domain, signup::verify_domain, signup::remove_domain, signup::delete_organisation,
        signup::list_requests, signup::approve, signup::reject,
        notifications::list, notifications::unread_count, notifications::mark_read, notifications::mark_all_read,
        workspace::search, workspace::home_summary,
        ai::get_settings, ai::put_settings, ai::usage, ai::model_prices, ai::put_model_price, ai::providers, ai::models, ai::test_connection, ai::status, ai::tools, ai::ask,
        email::get_settings, email::put_settings, email::test, email::context, email::send, email::resend, email::list, email::status,
        modules::list, modules::set,
        custom_fields::list, custom_fields::create, custom_fields::update,
        saved_views::list, saved_views::save, saved_views::delete,
        glossary::current, glossary::history, glossary::version, glossary::save,
        dashboards::list, dashboards::roles, dashboards::home, dashboards::get, dashboards::create, dashboards::update, dashboards::add_tile, dashboards::delete, dashboards::set_home, dashboards::clear_home,
        reports::datasets, reports::run, reports::list, reports::create, reports::update, reports::delete, reports::pin, reports::unpin,
        imports::list, imports::validate, imports::run,
        exports::list, exports::run,
        requisitions::list, requisitions::get, requisitions::create, requisitions::update, requisitions::submit, requisitions::approve,
        requisitions::reject, requisitions::cancel, requisitions::convert, requisitions::get_policy, requisitions::put_policy,
        transfers::list, transfers::get, transfers::create,
        counts::list, counts::get, counts::open, counts::update, counts::post_count, counts::cancel,
        reservations::list, reservations::get, reservations::create, reservations::release, reservations::fulfil,
        finance::list_accounts, finance::create_account, finance::update_account, finance::apply_template,
        finance::list_periods, finance::create_period, finance::close_period, finance::reopen_period,
        finance::list_years, finance::create_year, finance::close_year, finance::reopen_year, audit_chain::numbering_status,
        finance::list_entries, finance::get_entry, finance::create_entry, finance::post_entry, finance::reverse_entry,
        control_tower::money, control_tower::operations, control_tower::control,
        finance::trial_balance, finance::profit_loss, finance::balance_sheet, finance::cash_flow, finance::account_lines,
        controlling::list_cost_centres, controlling::create_cost_centre, controlling::update_cost_centre, controlling::cost_centre_report,
        controlling::list_budgets, controlling::get_budget, controlling::create_budget, controlling::budget_variance,
        manufacturing::list_boms, manufacturing::get_bom, manufacturing::create_bom,
        manufacturing::list_orders, manufacturing::get_order, manufacturing::create_order, manufacturing::release_order,
        manufacturing::cancel_order, manufacturing::complete_order, manufacturing::reverse_completion, manufacturing::shortages,
        payables::get_account_settings, payables::put_account_settings, payables::get_ap_settings, payables::put_ap_settings,
        payables::list_invoices, payables::get_invoice, payables::create_invoice, payables::match_invoice, payables::post_invoice,
        payables::cancel_invoice, payables::list_payments, payables::get_payment, payables::create_payment, payables::post_payment,
        payables::aging, payables::statement, fx::settlement_preview, fx::revaluation_preview, fx::post_revaluation,
        receivables::order_billing, receivables::list_invoices, receivables::get_invoice, receivables::create_invoice,
        receivables::post_invoice, receivables::void_invoice, receivables::list_receipts, receivables::get_receipt,
        receivables::create_receipt, receivables::post_receipt, receivables::aging, receivables::statement,
        stock_posting::list_rules, stock_posting::rule_defaults, stock_posting::put_rules, stock_posting::valuation, stock_posting::document_journals,
        sales::list_quotations, sales::get_quotation, sales::create_quotation, sales::update_quotation, sales::send, sales::accept,
        sales::reject, sales::expire, sales::quotation_to_order,
        sales::list_orders, sales::get_order, sales::create_order, sales::update_order, sales::confirm_order, sales::cancel_order,
        sales::list_deliveries, sales::list_order_deliveries, sales::get_delivery, sales::create_delivery, sales::reverse_delivery,
        customers::list, customers::get, customers::create, customers::update,
        webhooks::events, webhooks::list, webhooks::create, webhooks::update, webhooks::deliveries, webhooks::retry,
        users::list, users::list_roles, users::list_permissions, users::create_role, users::update_role, users::delete_role, users::create, users::set_roles, users::set_active, users::reset_password, users::reset_link,
        onboarding::packs, onboarding::status, onboarding::apply, onboarding::list, onboarding::create, onboarding::resend,
        onboarding::revoke, onboarding::lookup, onboarding::accept,
        branding::get, branding::put, branding::get_logo, branding::put_logo, branding::delete_logo,
        signatures::get_own, signatures::put_own, signatures::delete_own, signatures::po_signers, signatures::po_signature, signatures::doc_signers, signatures::doc_signature,
        audit_chain::status, audit_chain::verify,
        organisation::list_companies, organisation::create_company,
        organisation::list_warehouses, organisation::create_warehouse, organisation::update_warehouse,
        master_data::list_suppliers, master_data::get_supplier, master_data::create_supplier, master_data::update_supplier,
        master_data::list_units, master_data::create_unit,
        master_data::list_unit_conversions, master_data::create_unit_conversion,
        master_data::list_products, master_data::get_product, master_data::create_product, master_data::update_product
    ),
    components(schemas(
        atlas_email::EmailSettings, atlas_email::EmailSettingsInput, atlas_email::EmailTestInput, atlas_email::EmailTestResult, atlas_email::EmailContext,
        atlas_email::SendEmailInput, atlas_email::StatementRange, email::ResendInput, atlas_email::EmailMessage, atlas_email::EmailStatus, ai::AiStatus, ai::ToolInfo, ai::AskInput, atlas_ai::Settings, atlas_ai::SettingsInput, atlas_ai::UsageReport, atlas_ai::UsageRow, atlas_ai::ModelPrice, atlas_ai::ModelPriceInput, atlas_ai::ProbeInput, atlas_ai::ProbeResult, atlas_ai::ModelInfo, ai::ProviderInfo, atlas_ai::Answer, atlas_ai::ToolCallLog,
        atlas_notifications::Notification, atlas_notifications::Page, notifications::UnreadCount,
        atlas_search::Results, atlas_search::Group, atlas_search::Hit, workspace::HomeSummary,
        system::Me, system::MeDemo, system::ProfileInput, atlas_administration::RoleInput, atlas_administration::ModuleRow, modules::ModuleInput, atlas_administration::UserRow, atlas_administration::UserPage, atlas_administration::RoleRow, atlas_administration::NewUser,
        users::CreatedUser, users::RolesInput, users::ActiveInput, users::PasswordReset, users::ResetLink, system::ErrorBody, system::ErrorDetail,
        native_auth::LoginBody, native_auth::Session, native_auth::SessionUser, native_auth::SessionView,
        native_auth::ChangePasswordBody, native_auth::MfaStatus, native_auth::MfaEnrolment, native_auth::MfaCodeBody, native_auth::MfaRecoveryCodes, native_auth::ForgotBody, native_auth::ResetBody,
        atlas_partners::PartnerLink, atlas_partners::PartnerInviteInput, atlas_partners::PartnerInvitation, atlas_partners::PartnerPreview, partners::TokenBody, partners::AcceptBody,
        atlas_partners::messages::PartnerSent, atlas_partners::messages::PoPartner, atlas_partners::messages::PoEvent,
        atlas_partners::incoming::IncomingSummary, atlas_partners::incoming::IncomingOrder, atlas_partners::incoming::IncomingLine,
        atlas_partners::incoming::IncomingConfirmInput, atlas_partners::incoming::ConfirmLineInput, atlas_partners::incoming::IncomingRejectInput,
        atlas_partners::incoming::IncomingShipInput, atlas_partners::incoming::ShipLineInput, atlas_partners::incoming::IncomingInvoiceInput,
        demo::TryBody, signup::SignupConfig, signup::SlugAnswer, signup::SignupBody, signup::PublicOrganisation, signup::JoinBody, signup::JoinAnswer, signup::DeleteOrganisationBody,
        signup::OrganisationView, signup::DomainInput, atlas_onboarding::organisation::OrgSettings, atlas_onboarding::organisation::SettingsPatch,
        atlas_onboarding::organisation::DomainView, atlas_onboarding::organisation::JoinRequest,
        atlas_onboarding::setup::PackInfo, atlas_onboarding::setup::SetupInput, atlas_onboarding::setup::SetupRecord, atlas_onboarding::setup::SetupResult,
        atlas_onboarding::setup::SetupItem, atlas_onboarding::setup::SetupStatus, atlas_onboarding::invitations::Invitation, atlas_onboarding::invitations::Issued,
        onboarding::InviteInput, onboarding::InvitationPreview, onboarding::AcceptInput, onboarding::Accepted,
        audit_chain::ChainStatus, audit_chain::VerifyResult,
        atlas_organisation::branding::Branding, atlas_organisation::branding::BrandingInput,
        atlas_procurement::approvals::Signers, atlas_procurement::approvals::Signer, atlas_administration::signature::DocSigners, atlas_administration::signature::DocSigner,
        atlas_organisation::Company, atlas_organisation::NewCompany, atlas_organisation::Warehouse,
        atlas_organisation::NewWarehouse, atlas_organisation::WarehousePatch,
        atlas_procurement::PurchaseOrder, atlas_procurement::PurchaseOrderInput, atlas_procurement::NewLine,
        procurement::ReverseInput, atlas_procurement::GoodsReceipt, atlas_procurement::ReceiptInput, atlas_procurement::ReceiptLineInput,
        atlas_procurement::ReceiptHeader, atlas_procurement::ReceiptLine,
        atlas_procurement::approvals::PolicyStep, atlas_procurement::approvals::PolicyView, atlas_procurement::approvals::PolicyInput,
        atlas_procurement::approvals::StepInput, atlas_procurement::approvals::StepProgress, atlas_procurement::approvals::Progress, atlas_procurement::approvals::InboxItem, atlas_procurement::approvals::SendBackInput, atlas_procurement::approvals::SentBack, atlas_procurement::approvals::InboxPage,
        atlas_inventory::Balance, atlas_inventory::BalancePage, atlas_inventory::Movement, atlas_inventory::MovementPage,
        atlas_inventory::LowStock, atlas_inventory::ReorderLevel, atlas_inventory::SetReorderLevel,
        atlas_procurement::Summary, atlas_procurement::SummaryPage, atlas_procurement::StatusCount,
        atlas_master_data::UnitConversion, atlas_master_data::NewUnitConversion, atlas_procurement::Header, atlas_procurement::Line,
        atlas_procurement::requisitions::Requisition, atlas_procurement::requisitions::RequisitionHeader, atlas_procurement::requisitions::RequisitionLine,
        atlas_procurement::requisitions::RequisitionSummary, atlas_procurement::requisitions::RequisitionPage, atlas_procurement::requisitions::RequisitionInput,
        atlas_procurement::requisitions::RequisitionLineInput, atlas_procurement::requisitions::Rejection, atlas_procurement::requisitions::ConvertInput,
        atlas_procurement::requisitions::PriceInput, atlas_procurement::requisitions::RequisitionApproval, atlas_procurement::requisitions::RequisitionPolicy, atlas_procurement::requisitions::RequisitionPolicyInput,
        atlas_inventory::transfers::Transfer, atlas_inventory::transfers::TransferHeader, atlas_inventory::transfers::TransferLine,
        atlas_inventory::transfers::TransferSummary, atlas_inventory::transfers::TransferPage, atlas_inventory::transfers::TransferInput,
        atlas_inventory::transfers::TransferLineInput,
        atlas_inventory::counts::Count, atlas_inventory::counts::CountHeader, atlas_inventory::counts::CountLine,
        atlas_inventory::counts::CountSummary, atlas_inventory::counts::CountPage, atlas_inventory::counts::OpenCount,
        atlas_inventory::counts::CountUpdate, atlas_inventory::counts::CountedLine,
        atlas_inventory::reports::LedgerRow, atlas_inventory::reports::LedgerPage, atlas_inventory::reports::WarehouseOverview,
        atlas_inventory::reservations::Reservation, atlas_inventory::reservations::ReservationPage, atlas_inventory::reservations::ReservationInput,
        atlas_webhooks::Endpoint, atlas_webhooks::WithSecret, atlas_webhooks::NewEndpoint, atlas_webhooks::EndpointPatch, atlas_webhooks::Delivery,
        atlas_administration::saved_views::SavedView, atlas_administration::saved_views::SavedViewInput,
        atlas_administration::reports::Catalogue, atlas_administration::reports::DatasetInfo, atlas_administration::reports::KeyLabel, atlas_administration::reports::MeasureInfo,
        atlas_administration::reports::FilterInfo, atlas_administration::reports::ExampleReport, atlas_administration::reports::ReportRequest, atlas_administration::reports::FilterSpec,
        atlas_administration::reports::SortSpec, atlas_administration::reports::ReportResult, atlas_administration::reports::Column,
        atlas_administration::glossary::GlossaryVersion, atlas_administration::glossary::GlossaryHistoryItem, atlas_administration::glossary::GlossaryInput,
        atlas_administration::dashboards::Dashboard, atlas_administration::dashboards::DashboardDetail, atlas_administration::dashboards::DashboardInput,
        atlas_administration::dashboards::Tile, atlas_administration::dashboards::RoleOption, dashboards::AddTile,
        atlas_administration::saved_reports::SavedReport, atlas_administration::saved_reports::SavedReportInput,
        atlas_master_data::custom_fields::FieldDef,atlas_master_data::custom_fields::NewFieldDef, atlas_master_data::custom_fields::FieldDefPatch,
        finance::TemplateInput, atlas_finance::Account, atlas_finance::AccountInput, atlas_finance::AccountPatch,
        atlas_finance::Period, atlas_finance::PeriodInput, atlas_finance::fiscal::FiscalYear, atlas_finance::fiscal::FiscalYears, atlas_finance::fiscal::FiscalYearInput,
        atlas_finance::fiscal::NumberingReport, atlas_finance::fiscal::SeriesReport, atlas_finance::TrialBalance, atlas_finance::TrialBalanceRow, atlas_finance::CurrencyTotal,
        control_tower::MoneySummary, control_tower::Kpi, control_tower::MonthPoint, control_tower::AmountBucket, control_tower::Ranked,
        control_tower::OperationsSummary, control_tower::StatusCount, control_tower::CountBucket, control_tower::WarehouseValue,
        control_tower::ControlSummary, control_tower::IntegrityStatus, control_tower::Activity,
        atlas_finance::statements::Figure, atlas_finance::statements::StatementAccount, atlas_finance::statements::ProfitLoss, atlas_finance::statements::BalanceSheet,
        atlas_finance::statements::AccountLine, atlas_finance::statements::AccountLines, atlas_finance::statements::CashFlow,
        atlas_finance::journal::Entry, atlas_finance::journal::EntryHeader, atlas_finance::journal::EntryLine, atlas_finance::journal::EntryPage,
        atlas_finance::journal::EntryInput, atlas_finance::journal::LineInput, atlas_finance::journal::ReverseInput,
        atlas_controlling::CostCentre, atlas_controlling::CostCentreInput, atlas_controlling::CostCentreUpdate, atlas_controlling::CostCentreReport,
        atlas_controlling::ReportRow, atlas_controlling::RollupRow, atlas_controlling::Budget, atlas_controlling::BudgetHeader,
        atlas_controlling::BudgetLine, atlas_controlling::BudgetInput, atlas_controlling::BudgetLineInput, atlas_controlling::VarianceRow,
        atlas_manufacturing::BomInput, atlas_manufacturing::BomLineInput, atlas_manufacturing::BomHeader, atlas_manufacturing::BomLine,
        atlas_manufacturing::Bom, atlas_manufacturing::ProductionOrderInput, atlas_manufacturing::ProductionOrder, atlas_manufacturing::ProductionOrderDetail,
        atlas_manufacturing::ProductionOrderPage, atlas_manufacturing::ProductionOrderComponent, atlas_manufacturing::Completion,
        atlas_manufacturing::CompleteInput, atlas_manufacturing::ShortageRow, manufacturing::ReverseBody,
        atlas_finance::stock_posting::PostingRule, atlas_finance::stock_posting::RuleInput, atlas_finance::stock_posting::RulesInput,
        atlas_finance::stock_posting::DefaultRule, atlas_finance::stock_posting::RuleDefaults, atlas_finance::stock_posting::DocumentJournal,
        atlas_finance::stock_posting::ValuationRow, atlas_finance::stock_posting::Reconciliation, atlas_finance::stock_posting::ValuationReport,
        fx::SettlementPreview, fx::RevaluationInput, atlas_finance::reval::RevalPreview, atlas_finance::reval::RevalLine, atlas_finance::reval::Revaluation, atlas_finance::fx::Settlement, atlas_finance::fx::SettlementLine, atlas_finance::fx::Side,
        payables::PostInvoiceInput, atlas_finance::ap::AccountSettings, atlas_finance::ap::AccountSettingsInput, atlas_finance::ap::ApSettings,
        atlas_finance::ap::Invoice, atlas_finance::ap::InvoiceHeader, atlas_finance::ap::InvoiceLine, atlas_finance::ap::InvoicePage,
        atlas_finance::ap::InvoiceInput, atlas_finance::ap::InvoiceLineInput, atlas_finance::ap::CancelInput,
        atlas_finance::ap::MatchResult, atlas_finance::ap::MatchLine,
        atlas_finance::payments::Payment, atlas_finance::payments::PaymentHeader, atlas_finance::payments::PaymentPage,
        atlas_finance::payments::PaymentInput, atlas_finance::payments::AllocationInput, atlas_finance::payments::AllocationLine,
        atlas_finance::payments::AgingReport, atlas_finance::payments::AgingRow, atlas_finance::payments::OpenItem,
        atlas_finance::payments::Statement, atlas_finance::payments::StatementRow,
        atlas_finance::ar::CustomerInvoice, atlas_finance::ar::CustomerInvoiceHeader, atlas_finance::ar::CustomerInvoiceLine,
        atlas_finance::ar::CustomerInvoicePage, atlas_finance::ar::CustomerInvoiceInput, atlas_finance::ar::CustomerInvoiceLineInput,
        atlas_finance::ar::VoidInput, atlas_finance::ar::OrderBilling, atlas_finance::ar::BillingLine, atlas_finance::ar::InvoiceRef, atlas_finance::ar::CustomerReceiptRef,
        atlas_finance::ar::CustomerReceipt, atlas_finance::ar::CustomerReceiptHeader, atlas_finance::ar::CustomerReceiptPage, atlas_finance::ar::CustomerReceiptInput,
        atlas_finance::ar::ReceiptAllocationInput, atlas_finance::ar::ReceiptAllocationLine,
        atlas_finance::ar::ArAgingReport, atlas_finance::ar::ArAgingRow, atlas_finance::ar::ArOpenItem,
        atlas_finance::ar::ArStatement, atlas_finance::ar::ArStatementRow,
        atlas_sales::SalesLineInput, atlas_sales::SalesLine, atlas_sales::quotations::QuotationInput, atlas_sales::quotations::QuotationHeader,
        atlas_sales::quotations::Quotation, atlas_sales::quotations::QuotationPage,
        atlas_sales::orders::OrderInput, atlas_sales::orders::ConfirmInput, atlas_sales::orders::OrderHeader, atlas_sales::orders::Order,
        atlas_sales::orders::OrderPage,
        atlas_sales::deliveries::DeliveryInput, atlas_sales::deliveries::DeliveryLineInput, atlas_sales::deliveries::DeliveryReverseInput,
        atlas_sales::deliveries::DeliveryHeader, atlas_sales::deliveries::DeliveryLine, atlas_sales::deliveries::SalesDelivery, atlas_sales::deliveries::DeliveryPage,
        atlas_master_data::customers::Customer, atlas_master_data::customers::CustomerPage, atlas_master_data::customers::NewCustomer,
        atlas_master_data::customers::CustomerPatch,
        atlas_webhooks::Endpoint,atlas_webhooks::WithSecret, atlas_webhooks::NewEndpoint, atlas_webhooks::EndpointPatch, atlas_webhooks::Delivery,
        atlas_master_data::custom_fields::FieldDef, atlas_master_data::custom_fields::NewFieldDef, atlas_master_data::custom_fields::FieldDefPatch,
        atlas_master_data::Supplier, atlas_master_data::SupplierPage, atlas_master_data::NewSupplier, atlas_master_data::SupplierPatch,
        atlas_master_data::Unit, atlas_master_data::NewUnit, atlas_master_data::Product, atlas_master_data::ProductPage,
        atlas_master_data::NewProduct, atlas_master_data::ProductPatch,
        atlas_master_data::imports::ImportRequest, atlas_master_data::imports::ImportReport, atlas_master_data::imports::RowIssue,
        atlas_master_data::imports::ImportRecord, atlas_data_exchange::exports::ExportInfo,
        atlas_tax::TaxSettings, atlas_tax::TaxSettingsInput, atlas_tax::TaxCode, atlas_tax::TaxCodeInput, atlas_tax::TaxCodePatch,
        atlas_tax::TaxCodeAccount, atlas_tax::TaxCodeAccountInput, atlas_tax::TaxGroup, atlas_tax::TaxGroupInput, atlas_tax::TaxGroupPatch,
        atlas_tax::GroupMember, atlas_tax::Preset, atlas_tax::ExemptionInput, atlas_tax::Exemption, atlas_tax::ProductDefaults,
        atlas_tax::ProductDefaultsInput, atlas_tax::LineTaxRow, atlas_tax::report::TaxSummary, atlas_tax::report::TaxSummaryRow,
        atlas_tax::report::TaxDocumentRow, tax::PresetLoad,
        atlas_currency::Currency, atlas_currency::Rate, atlas_currency::RateInput, atlas_currency::Quote, atlas_currency::Conversion,
        atlas_currency::CurrencySettings, atlas_currency::CurrencySettingsInput, atlas_currency::DocKind, atlas_currency::ecb::FetchOutcome,
        currencies::BaseCurrencyInput, currencies::BaseCurrency, currencies::DocumentRateInput, currencies::DocumentRate
    )),
    modifiers(&BearerAuth)
)]
struct ApiDoc;

struct BearerAuth;
impl utoipa::Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
        openapi
            .components
            .get_or_insert_with(Default::default)
            .add_security_scheme(
                "bearer",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("JWT")
                        .build(),
                ),
            );
    }
}

/// Every route and layer; `routes` is the business surface, `hardening::layers` the operational wrapper (ADR 0024).
fn app(state: AppState) -> Router {
    hardening::layers(routes(state), hardening::Settings::from_env())
}

fn routes(state: AppState) -> Router {
    Router::new()
        .route("/openapi.json", get(|| async { Json(ApiDoc::openapi()) }))
        .route("/health", get(system::health))
        .route("/livez", get(system::livez))
        .route("/readyz", get(system::readyz))
        .route("/version", get(system::version))
        .route("/metrics", get(system::metrics))
        .route("/.well-known/jwks.json", get(native_auth::jwks))
        .route("/auth/login", post(native_auth::login))
        .route("/auth/refresh", post(native_auth::refresh))
        .route("/auth/logout", post(native_auth::logout))
        .route("/auth/logout-all", post(native_auth::logout_all))
        .route("/auth/sessions", get(native_auth::sessions))
        .route("/auth/change-password", post(native_auth::change_password))
        .route("/auth/mfa", get(native_auth::mfa_status))
        .route("/auth/mfa/enrol", post(native_auth::mfa_enrol))
        .route("/auth/mfa/confirm", post(native_auth::mfa_confirm))
        .route("/auth/mfa/disable", post(native_auth::mfa_disable))
        .route("/auth/forgot-password", post(native_auth::forgot_password))
        .route("/auth/reset-password", post(native_auth::reset_password))
        .route("/signup/config", get(signup::config))
        .route("/signup/slug-available", get(signup::slug_available))
        .route("/signup", post(signup::signup))
        .route("/demo/try", post(demo::try_demo))
        .route("/organisations/by-host", get(signup::by_host))
        .route("/organisations/{slug}/logo", get(signup::logo))
        .route("/organisations/{slug}/join-requests", post(signup::join))
        .route("/domains/allowed", get(signup::allowed))
        .route(
            "/organisation",
            get(signup::get)
                .patch(signup::update)
                .delete(signup::delete_organisation),
        )
        .route("/organisation/domains", post(signup::add_domain))
        .route(
            "/organisation/domains/{id}/verify",
            post(signup::verify_domain),
        )
        .route(
            "/organisation/domains/{id}",
            axum::routing::delete(signup::remove_domain),
        )
        .route("/join-requests", get(signup::list_requests))
        .route("/join-requests/{id}/approve", post(signup::approve))
        .route("/join-requests/{id}/reject", post(signup::reject))
        .route("/me", get(system::me).patch(system::update_profile))
        .route("/notifications", get(notifications::list))
        .route(
            "/notifications/unread-count",
            get(notifications::unread_count),
        )
        .route(
            "/notifications/read-all",
            post(notifications::mark_all_read),
        )
        .route("/notifications/{id}/read", post(notifications::mark_read))
        .route("/search", get(workspace::search))
        .route("/home/summary", get(workspace::home_summary))
        .route("/ai/settings", get(ai::get_settings).put(ai::put_settings))
        .route("/ai/providers", get(ai::providers))
        .route("/ai/usage", get(ai::usage))
        .route(
            "/ai/model-prices",
            get(ai::model_prices).put(ai::put_model_price),
        )
        .route("/ai/models", post(ai::models))
        .route("/ai/test", post(ai::test_connection))
        .route("/ai/status", get(ai::status))
        .route("/ai/tools", get(ai::tools))
        .route("/ai/ask", post(ai::ask))
        .route(
            "/email/settings",
            get(email::get_settings).put(email::put_settings),
        )
        .route("/email/test", post(email::test))
        .route("/email/context", get(email::context))
        .route("/email/status", get(email::status))
        .route("/email/messages/resend", post(email::resend))
        .route("/email/messages", get(email::list).post(email::send))
        .route("/setup/packs", get(onboarding::packs))
        .route("/setup/status", get(onboarding::status))
        .route("/setup/apply", post(onboarding::apply))
        .route(
            "/invitations",
            get(onboarding::list).post(onboarding::create),
        )
        .route("/invitations/lookup", get(onboarding::lookup))
        .route("/invitations/accept", post(onboarding::accept))
        .route("/invitations/{id}/resend", post(onboarding::resend))
        .route("/invitations/{id}/revoke", post(onboarding::revoke))
        .route("/users", get(users::list).post(users::create))
        .route("/roles", get(users::list_roles).post(users::create_role))
        .route(
            "/roles/{id}",
            put(users::update_role).delete(users::delete_role),
        )
        .route("/permissions", get(users::list_permissions))
        .route(
            "/custom-fields",
            get(custom_fields::list).post(custom_fields::create),
        )
        .route("/custom-fields/{id}", patch(custom_fields::update))
        .route(
            "/saved-views",
            get(saved_views::list).put(saved_views::save),
        )
        .route("/reports/datasets", get(reports::datasets))
        .route("/reports/run", post(reports::run))
        .route("/saved-reports", get(reports::list).post(reports::create))
        .route(
            "/saved-reports/{id}",
            put(reports::update).delete(reports::delete),
        )
        .route(
            "/saved-reports/{id}/pin",
            put(reports::pin).delete(reports::unpin),
        )
        .route("/glossary", get(glossary::current).put(glossary::save))
        .route("/glossary/versions", get(glossary::history))
        .route("/glossary/versions/{version}", get(glossary::version))
        .route(
            "/dashboards",
            get(dashboards::list).post(dashboards::create),
        )
        .route("/dashboards/roles", get(dashboards::roles))
        .route("/dashboards/home", get(dashboards::home))
        .route(
            "/dashboards/{id}",
            get(dashboards::get)
                .put(dashboards::update)
                .delete(dashboards::delete),
        )
        .route("/dashboards/{id}/tiles", post(dashboards::add_tile))
        .route(
            "/dashboards/{id}/home",
            put(dashboards::set_home).delete(dashboards::clear_home),
        )
        .route("/exports", get(exports::list))
        .route("/exports/{entity}", get(exports::run))
        .route("/imports", get(imports::list))
        .route("/imports/{entity}", post(imports::run))
        .route("/imports/{entity}/validate", post(imports::validate))
        .route(
            "/saved-views/{id}",
            axum::routing::delete(saved_views::delete),
        )
        .route(
            "/purchase-requisitions",
            get(requisitions::list).post(requisitions::create),
        )
        .route(
            "/purchase-requisitions/{id}",
            get(requisitions::get).put(requisitions::update),
        )
        .route(
            "/purchase-requisitions/{id}/submit",
            post(requisitions::submit),
        )
        .route(
            "/purchase-requisitions/{id}/approve",
            post(requisitions::approve),
        )
        .route(
            "/purchase-requisitions/{id}/reject",
            post(requisitions::reject),
        )
        .route(
            "/purchase-requisitions/{id}/cancel",
            post(requisitions::cancel),
        )
        .route(
            "/purchase-requisitions/{id}/convert",
            post(requisitions::convert),
        )
        .route(
            "/stock-transfers",
            get(transfers::list).post(transfers::create),
        )
        .route("/stock-transfers/{id}", get(transfers::get))
        .route("/stock-counts", get(counts::list).post(counts::open))
        .route("/stock-counts/{id}", get(counts::get).put(counts::update))
        .route("/stock-counts/{id}/post", post(counts::post_count))
        .route("/stock-counts/{id}/cancel", post(counts::cancel))
        .route(
            "/stock-reservations",
            get(reservations::list).post(reservations::create),
        )
        .route("/stock-reservations/{id}", get(reservations::get))
        .route(
            "/stock-reservations/{id}/release",
            post(reservations::release),
        )
        .route(
            "/stock-reservations/{id}/fulfil",
            post(reservations::fulfil),
        )
        .route(
            "/accounts",
            get(finance::list_accounts).post(finance::create_account),
        )
        .route("/accounts/template", post(finance::apply_template))
        .route("/accounts/{id}", patch(finance::update_account))
        .route(
            "/fiscal-periods",
            get(finance::list_periods).post(finance::create_period),
        )
        .route("/fiscal-periods/{id}/close", post(finance::close_period))
        .route("/fiscal-periods/{id}/reopen", post(finance::reopen_period))
        .route(
            "/fiscal-years",
            get(finance::list_years).post(finance::create_year),
        )
        .route("/fiscal-years/{id}/close", post(finance::close_year))
        .route("/fiscal-years/{id}/reopen", post(finance::reopen_year))
        .route(
            "/audit/numbering/status",
            get(audit_chain::numbering_status),
        )
        .route(
            "/journal-entries",
            get(finance::list_entries).post(finance::create_entry),
        )
        .route("/journal-entries/{id}", get(finance::get_entry))
        .route("/journal-entries/{id}/post", post(finance::post_entry))
        .route(
            "/journal-entries/{id}/reverse",
            post(finance::reverse_entry),
        )
        .route("/trial-balance", get(finance::trial_balance))
        .route("/control-tower/money", get(control_tower::money))
        .route("/control-tower/operations", get(control_tower::operations))
        .route("/control-tower/control", get(control_tower::control))
        .route("/profit-loss", get(finance::profit_loss))
        .route("/balance-sheet", get(finance::balance_sheet))
        .route("/cash-flow", get(finance::cash_flow))
        .route("/account-lines", get(finance::account_lines))
        .route(
            "/cost-centres",
            get(controlling::list_cost_centres).post(controlling::create_cost_centre),
        )
        .route("/cost-centres/{id}", put(controlling::update_cost_centre))
        .route("/cost-centre-report", get(controlling::cost_centre_report))
        .route(
            "/budgets",
            get(controlling::list_budgets).post(controlling::create_budget),
        )
        .route("/budgets/{id}", get(controlling::get_budget))
        .route("/budget-variance", get(controlling::budget_variance))
        .route(
            "/boms",
            get(manufacturing::list_boms).post(manufacturing::create_bom),
        )
        .route("/boms/{id}", get(manufacturing::get_bom))
        .route(
            "/production-orders",
            get(manufacturing::list_orders).post(manufacturing::create_order),
        )
        .route("/production-orders/{id}", get(manufacturing::get_order))
        .route(
            "/production-orders/{id}/release",
            post(manufacturing::release_order),
        )
        .route(
            "/production-orders/{id}/cancel",
            post(manufacturing::cancel_order),
        )
        .route(
            "/production-orders/{id}/complete",
            post(manufacturing::complete_order),
        )
        .route(
            "/production-orders/{id}/completions/{completion_id}/reverse",
            post(manufacturing::reverse_completion),
        )
        .route("/production-shortages", get(manufacturing::shortages))
        .route(
            "/finance/account-settings",
            get(payables::get_account_settings).put(payables::put_account_settings),
        )
        .route(
            "/finance/ap-settings",
            get(payables::get_ap_settings).put(payables::put_ap_settings),
        )
        .route(
            "/supplier-invoices",
            get(payables::list_invoices).post(payables::create_invoice),
        )
        .route("/supplier-invoices/{id}", get(payables::get_invoice))
        .route(
            "/supplier-invoices/{id}/match",
            get(payables::match_invoice),
        )
        .route("/supplier-invoices/{id}/post", post(payables::post_invoice))
        .route(
            "/supplier-invoices/{id}/cancel",
            post(payables::cancel_invoice),
        )
        .route(
            "/supplier-payments",
            get(payables::list_payments).post(payables::create_payment),
        )
        .route("/supplier-payments/{id}", get(payables::get_payment))
        .route("/supplier-payments/{id}/post", post(payables::post_payment))
        .route("/fx/settlement-preview", get(fx::settlement_preview))
        .route("/fx/revaluation-preview", get(fx::revaluation_preview))
        .route("/fx/revaluation", post(fx::post_revaluation))
        .route("/ap/aging", get(payables::aging))
        .route("/suppliers/{id}/statement", get(payables::statement))
        .route(
            "/customer-invoices",
            get(receivables::list_invoices).post(receivables::create_invoice),
        )
        .route("/customer-invoices/{id}", get(receivables::get_invoice))
        .route(
            "/customer-invoices/{id}/post",
            post(receivables::post_invoice),
        )
        .route(
            "/customer-invoices/{id}/void",
            post(receivables::void_invoice),
        )
        .route(
            "/customer-receipts",
            get(receivables::list_receipts).post(receivables::create_receipt),
        )
        .route("/customer-receipts/{id}", get(receivables::get_receipt))
        .route(
            "/customer-receipts/{id}/post",
            post(receivables::post_receipt),
        )
        .route(
            "/posting-rules",
            get(stock_posting::list_rules).put(stock_posting::put_rules),
        )
        .route("/posting-rules/defaults", get(stock_posting::rule_defaults))
        .route("/stock-valuation", get(stock_posting::valuation))
        .route(
            "/stock-documents/{source_type}/{id}/journals",
            get(stock_posting::document_journals),
        )
        .route("/ar/aging", get(receivables::aging))
        .route("/customers/{id}/statement", get(receivables::statement))
        .route(
            "/sales-orders/{id}/billing",
            get(receivables::order_billing),
        )
        .route("/customers", get(customers::list).post(customers::create))
        .route(
            "/customers/{id}",
            get(customers::get).patch(customers::update),
        )
        .route(
            "/quotations",
            get(sales::list_quotations).post(sales::create_quotation),
        )
        .route(
            "/quotations/{id}",
            get(sales::get_quotation).put(sales::update_quotation),
        )
        .route("/quotations/{id}/send", post(sales::send))
        .route("/quotations/{id}/accept", post(sales::accept))
        .route("/quotations/{id}/reject", post(sales::reject))
        .route("/quotations/{id}/expire", post(sales::expire))
        .route(
            "/quotations/{id}/sales-order",
            post(sales::quotation_to_order),
        )
        .route(
            "/sales-orders",
            get(sales::list_orders).post(sales::create_order),
        )
        .route(
            "/sales-orders/{id}",
            get(sales::get_order).put(sales::update_order),
        )
        .route("/sales-orders/{id}/confirm", post(sales::confirm_order))
        .route("/sales-orders/{id}/cancel", post(sales::cancel_order))
        .route(
            "/sales-orders/{id}/deliveries",
            get(sales::list_order_deliveries).post(sales::create_delivery),
        )
        .route("/deliveries", get(sales::list_deliveries))
        .route("/deliveries/{id}", get(sales::get_delivery))
        .route("/deliveries/{id}/reverse", post(sales::reverse_delivery))
        .route("/webhook-events", get(webhooks::events))
        .route(
            "/webhook-endpoints",
            get(webhooks::list).post(webhooks::create),
        )
        .route("/webhook-endpoints/{id}", patch(webhooks::update))
        .route(
            "/webhook-endpoints/{id}/deliveries",
            get(webhooks::deliveries),
        )
        .route("/webhook-deliveries/{id}/retry", post(webhooks::retry))
        .route("/modules", get(modules::list))
        .route("/modules/{id}", put(modules::set))
        .route("/users/{id}/roles", put(users::set_roles))
        .route("/users/{id}/active", post(users::set_active))
        .route("/users/{id}/reset-password", post(users::reset_password))
        .route("/users/{id}/reset-link", post(users::reset_link))
        .route("/audit/chain/status", get(audit_chain::status))
        .route("/audit/chain/verify", post(audit_chain::verify))
        .route(
            "/companies",
            get(organisation::list_companies).post(organisation::create_company),
        )
        .route(
            "/warehouses",
            get(organisation::list_warehouses).post(organisation::create_warehouse),
        )
        .route("/warehouses/{id}", patch(organisation::update_warehouse))
        .route(
            "/suppliers",
            get(master_data::list_suppliers).post(master_data::create_supplier),
        )
        .route(
            "/suppliers/{id}",
            get(master_data::get_supplier).patch(master_data::update_supplier),
        )
        .route(
            "/purchase-orders",
            get(procurement::list).post(procurement::create),
        )
        .route("/purchase-orders/counts", get(procurement::counts))
        .route(
            "/purchase-orders/{id}",
            get(procurement::get).put(procurement::update),
        )
        .route(
            "/purchase-orders/{id}/send-to-supplier",
            post(partners::send_order),
        )
        .route(
            "/purchase-orders/{id}/partner",
            get(partners::order_partner),
        )
        .route("/partners/links", get(partners::list_links))
        .route("/partners/invitations", post(partners::invite))
        .route("/partners/links/{id}/revoke", post(partners::revoke))
        .route("/partner/invitation", get(partners::preview))
        .route("/partner/decline", post(partners::decline))
        .route("/partner/accept", post(partners::accept))
        .route("/incoming-orders", get(partners::list_incoming))
        .route("/incoming-orders/{id}", get(partners::get_incoming))
        .route("/incoming-orders/{id}/confirm", post(partners::confirm))
        .route("/incoming-orders/{id}/reject", post(partners::reject))
        .route("/incoming-orders/{id}/ship", post(partners::ship))
        .route("/incoming-orders/{id}/invoice", post(partners::invoice))
        .route("/purchase-orders/{id}/approve", post(procurement::approve))
        .route("/purchase-orders/{id}/cancel", post(procurement::cancel))
        .route("/purchase-orders/{id}/approval", get(approvals::progress))
        .route(
            "/purchase-orders/{id}/send-back",
            post(approvals::send_back),
        )
        .route(
            "/requisition-approval-policy",
            get(requisitions::get_policy).put(requisitions::put_policy),
        )
        .route("/approvals/inbox", get(approvals::inbox))
        .route(
            "/me/signature",
            get(signatures::get_own)
                .put(signatures::put_own)
                .delete(signatures::delete_own),
        )
        .route("/purchase-orders/{id}/signers", get(signatures::po_signers))
        .route(
            "/purchase-orders/{id}/signers/{user_id}/signature",
            get(signatures::po_signature),
        )
        .route(
            "/documents/{kind}/{id}/signers",
            get(signatures::doc_signers),
        )
        .route(
            "/documents/{kind}/{id}/signers/{user_id}/signature",
            get(signatures::doc_signature),
        )
        .route("/branding", get(branding::get).put(branding::put))
        .route(
            "/branding/logo",
            get(branding::get_logo)
                .put(branding::put_logo)
                .delete(branding::delete_logo),
        )
        .route(
            "/tax/settings",
            get(tax::get_settings).put(tax::put_settings),
        )
        .route("/currencies", get(currencies::list))
        .route(
            "/currencies/rates",
            get(currencies::list_rates).post(currencies::add_rate),
        )
        .route("/currencies/rate", get(currencies::get_rate))
        .route("/currencies/convert", get(currencies::convert))
        .route(
            "/currencies/settings",
            get(currencies::get_settings).put(currencies::put_settings),
        )
        .route("/currencies/fetch", post(currencies::fetch_now))
        .route(
            "/currencies/document-rate",
            axum::routing::put(currencies::set_document_rate),
        )
        .route(
            "/companies/{id}/base-currency",
            axum::routing::put(currencies::set_base),
        )
        .route("/tax/codes", get(tax::list_codes).post(tax::create_code))
        .route("/tax/codes/{id}", patch(tax::update_code))
        .route(
            "/tax/codes/{id}/account",
            axum::routing::put(tax::set_code_account),
        )
        .route("/tax/code-accounts", get(tax::list_code_accounts))
        .route("/tax/groups", get(tax::list_groups).post(tax::create_group))
        .route("/tax/groups/{id}", patch(tax::update_group))
        .route("/tax/presets", get(tax::list_presets))
        .route("/tax/presets/load", post(tax::load_presets))
        .route(
            "/tax/exemptions/{party}/{id}",
            get(tax::get_exemption).put(tax::set_exemption),
        )
        .route(
            "/tax/product-defaults/{id}",
            get(tax::get_product_defaults).put(tax::set_product_defaults),
        )
        .route("/tax/summary", get(tax::summary))
        .route("/tax/summary/documents", get(tax::summary_documents))
        .route("/workflows", get(workflows::list))
        .route(
            "/workflows/{doc_type}",
            axum::routing::put(workflows::publish),
        )
        .route(
            "/workflows/{doc_type}/active",
            axum::routing::delete(workflows::deactivate),
        )
        .route("/workflows/{doc_type}/explain", post(workflows::explain))
        .route(
            "/workflows/{doc_type}/{id}/timeline",
            get(workflows::timeline),
        )
        .route("/workflows/{doc_type}/{id}/decide", post(workflows::decide))
        .route(
            "/approval-policy",
            get(approvals::get_policy).put(approvals::put_policy),
        )
        .route(
            "/purchase-orders/{id}/receipts",
            get(procurement::list_receipts).post(procurement::receive),
        )
        .route(
            "/goods-receipts/{id}/reverse",
            post(procurement::reverse_receipt),
        )
        .route("/stock/balances", get(inventory::balances))
        .route("/stock/movements", get(inventory::movements))
        .route("/stock/ledger", get(stock_reports::ledger))
        .route("/stock/overview", get(stock_reports::overview))
        .route("/stock/low", get(inventory::low_stock))
        .route(
            "/reorder-levels",
            get(inventory::list_reorder_levels).put(inventory::set_reorder_level),
        )
        .route(
            "/units",
            get(master_data::list_units).post(master_data::create_unit),
        )
        .route(
            "/unit-conversions",
            get(master_data::list_unit_conversions).post(master_data::create_unit_conversion),
        )
        .route(
            "/products",
            get(master_data::list_products).post(master_data::create_product),
        )
        .route(
            "/products/{id}",
            get(master_data::get_product).patch(master_data::update_product),
        )
        .with_state(state)
        .fallback(system::not_found)
}

/// Just outside the routes and the timeout (so a timed-out request has an id too) and inside compression (the body is read as JSON).
pub(crate) fn with_request_id(router: Router) -> Router {
    router.layer(middleware::from_fn(request_id))
}

fn database_url() -> Result<String, Box<dyn std::error::Error>> {
    Ok(atlas_database::url_from_env()?)
}

pub(crate) async fn open_database(url: &str) -> Result<sqlx::PgPool, Box<dyn std::error::Error>> {
    Ok(atlas_database::open_checked(url).await?)
}

/// The settings that need no database, checked first so a missing address or key is reported before (and without) a connection attempt.
fn preflight() -> Result<(), Box<dyn std::error::Error>> {
    let public_url = std::env::var("ATLAS_PUBLIC_URL").map_err(|_| {
        "ATLAS_PUBLIC_URL is required (the address people use, e.g. https://atlas.example.com)"
    })?;
    atlas_identity::native::Signer::from_pem(&signing_pem()?, public_url.trim_end_matches('/'))?;
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("atlas-api: {e}");
        std::process::exit(1);
    }
}

/// `atlas-api migrate [--dry-run]`: apply pending migrations and exit (ADR 0027). Needs only `DATABASE_URL`.
/// `--dry-run` only lists what is pending (and still refuses a downgrade or an edited migration).
async fn migrate_command(url: &str, dry_run: bool) -> Result<(), Box<dyn std::error::Error>> {
    let pool = open_database(url).await?;
    if dry_run {
        let todo = atlas_database::pending(&pool).await?;
        for (v, name) in &todo {
            println!("pending {v:04} {name}");
        }
        println!("{} migration(s) pending", todo.len());
        return Ok(());
    }
    let started = Instant::now();
    let applied = atlas_database::migrate(&pool).await?;
    for m in &applied {
        println!(
            "applied {:04} {} ({} ms)",
            m.version, m.description, m.millis
        );
    }
    println!(
        "schema is at {:04}; {} migration(s) applied in {} ms",
        atlas_database::latest_migration(),
        applied.len(),
        started.elapsed().as_millis()
    );
    Ok(())
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // What this build is, without a database: the upgrade script reads it from the new image before migrating.
        Some("version") => {
            println!(
                "{}",
                serde_json::json!({"version": env!("CARGO_PKG_VERSION"), "git_sha": option_env!("ATLAS_GIT_SHA").filter(|s| !s.is_empty()),
                    "latest_migration": atlas_database::latest_migration(), "min_schema_supported": atlas_database::min_schema_supported()})
            );
            return Ok(());
        }
        Some("migrate") => {
            let url = database_url()?;
            return migrate_command(&url, args.get(1).map(String::as_str) == Some("--dry-run"))
                .await;
        }
        Some("audit") => {
            let url = database_url()?;
            return audit_cli::run(&url, &args[1..]).await;
        }
        Some("demo") => {
            let url = database_url()?;
            return demo::run(&url, &args[1..]).await;
        }
        Some(other) => {
            return Err(format!(
                "unknown command {other:?} (commands: migrate [--dry-run], version, audit, demo)"
            )
            .into())
        }
        None => {}
    }
    preflight()?;
    let url = database_url()?;
    hardening::init_logging();
    let pool = open_database(&url).await?;
    if atlas_database::auto_migrate() {
        for m in atlas_database::migrate(&pool).await? {
            tracing::info!(version = m.version, name = %m.description, ms = m.millis, "migration applied");
        }
    } else {
        // Still refuses a database newer than this binary or with an edited migration; pending ones only make /readyz fail.
        let todo = atlas_database::pending(&pool).await?;
        tracing::warn!(
            pending = todo.len(),
            "ATLAS_AUTO_MIGRATE=false: not migrating (run `atlas-api migrate`)"
        );
    }
    demo::check_permanent(&pool, &demo::DemoConfig::from_env()).await;
    let state = identity_state(pool)?;
    let addr = std::env::var("ATLAS_API_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".into());
    let listener = tokio::net::TcpListener::bind(&addr).await.map_err(|e| {
        format!("cannot listen on {addr}: {e}. Is another Atlas API already running there, or is ATLAS_API_ADDR wrong?")
    })?;
    tracing::info!("listening on {addr}");
    // Connect info (inside `serve`) gives native sign-in the client address for its rate limits. SIGTERM drains in-flight requests.
    let grace = std::time::Duration::from_secs(
        std::env::var("ATLAS_SHUTDOWN_GRACE_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20),
    );
    hardening::serve(listener, app(state), hardening::shutdown_signal(), grace).await?;
    tracing::info!("api stopped");
    Ok(())
}

/// The instance signing key (PEM): `ATLAS_SIGNING_KEY` or the file named by `ATLAS_SIGNING_KEY_FILE`. Also signs exported ledger heads.
pub(crate) fn signing_pem() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    Ok(match (
        std::env::var("ATLAS_SIGNING_KEY"),
        std::env::var("ATLAS_SIGNING_KEY_FILE"),
    ) {
        // One line with a literal \n between the PEM lines also works, so the key fits in a .env file.
        (Ok(k), _) if !k.trim().is_empty() => k.replace("\\n", "\n").into_bytes(),
        (_, Ok(path)) => std::fs::read(&path)
            .map_err(|e| format!("cannot read ATLAS_SIGNING_KEY_FILE {path}: {e}"))?,
        _ => {
            return Err("Atlas needs ATLAS_SIGNING_KEY (PEM) or ATLAS_SIGNING_KEY_FILE; make one with: openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072".into())
        }
    })
}

/// Atlas's own sign-in (ADR 0021, 0051), the only identity mode: the address people use, the signing key and the cookie
/// settings.
fn identity_state(pool: sqlx::PgPool) -> Result<AppState, Box<dyn std::error::Error>> {
    let public_url = std::env::var("ATLAS_PUBLIC_URL")
        .map_err(|_| {
            "ATLAS_PUBLIC_URL is required (the address people use, e.g. https://atlas.example.com)"
        })?
        .trim_end_matches('/')
        .to_owned();
    let pem = signing_pem()?;
    let org = signup::OrgConfig::from_env(&public_url);
    let signer = atlas_identity::native::Signer::from_pem(&pem, &public_url)?;
    tracing::info!(issuer = %signer.issuer(), "identity: native");
    atlas_identity::native::password::dummy_hash(); // computed now, so the first unknown-email sign-in is not slower than the rest
    Ok(AppState {
        pool,
        verifier: Arc::new(signer.verifier()),
        issuer: Arc::from(signer.issuer()),
        native: Arc::new(auth::NativeState {
            signer,
            mailer: Arc::new(atlas_identity::native::OutboxMailer),
            secure_cookie: public_url.starts_with("https://"),
            public_url,
            cookie_path: std::env::var("ATLAS_AUTH_COOKIE_PATH")
                .unwrap_or_else(|_| "/api/auth".into()),
            trusted_proxies: match std::env::var("ATLAS_TRUST_PROXY").as_deref() {
                Ok("true") => 1,
                Ok(n) => n.parse().unwrap_or(0),
                Err(_) => 0,
            },
            org,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::{
        body::{to_bytes, Body},
        http::Request,
    };
    use tower::ServiceExt;

    async fn get_with(id: Option<&str>) -> Response {
        let mut req = Request::builder().uri("/missing");
        if let Some(id) = id {
            req = req.header(REQUEST_ID, id);
        }
        with_request_id(Router::new().fallback(system::not_found))
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    /// The committed spec is what the TypeScript client is generated from. Regenerate with
    /// `UPDATE_OPENAPI=1 cargo test -p atlas-api openapi`.
    #[test]
    fn openapi_spec_matches_committed_contract() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/openapi/atlas.json"
        );
        let current = ApiDoc::openapi().to_pretty_json().unwrap() + "\n";
        if std::env::var("UPDATE_OPENAPI").is_ok() {
            std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
            std::fs::write(path, &current).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(path).unwrap_or_default(),
            current,
            "spec drifted: regenerate"
        );
    }

    /// Duplicate operation ids make the generated TypeScript client mix endpoints up (two `list` handlers did).
    #[test]
    fn openapi_operation_ids_are_unique() {
        let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let mut seen = std::collections::HashSet::new();
        for (path, item) in doc["paths"].as_object().unwrap() {
            for (method, op) in item.as_object().unwrap() {
                let id = op["operationId"].as_str().unwrap_or_default();
                assert!(
                    seen.insert(id.to_string()),
                    "duplicate operationId {id} at {method} {path}"
                );
            }
        }
    }

    #[tokio::test]
    async fn error_is_json_and_request_id_is_kept_or_generated() {
        let res = get_with(Some("abc-123")).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(res.headers()[REQUEST_ID], "abc-123");
        let body = to_bytes(res.into_body(), 1024).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"error":{"code":"not_found","message":"route not found","request_id":"abc-123"}}"#
        );

        // Unsafe input is replaced by a fresh UUID.
        let res = get_with(Some("bad id; drop")).await;
        assert_eq!(res.headers()[REQUEST_ID].len(), 36);
        assert_eq!(get_with(None).await.headers()[REQUEST_ID].len(), 36);
    }

    /// A 5xx carries the same id in the body as in the header, and nothing of what went wrong inside (SQL, paths).
    #[tokio::test]
    async fn server_error_body_has_the_request_id_and_leaks_nothing() {
        let router = with_request_id(Router::new().route(
            "/boom",
            get(|| async {
                Err::<(), _>(atlas_errors::ApiError::internal(
                    "error returned from database: relation \"secret_table\" does not exist; SELECT password_hash FROM users at /srv/atlas/src/x.rs:12",
                ))
            }),
        ));
        let res = router
            .oneshot(
                Request::builder()
                    .uri("/boom")
                    .header(REQUEST_ID, "req-500")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(res.headers()[REQUEST_ID], "req-500");
        let len: Option<usize> = res
            .headers()
            .get("content-length")
            .map(|v| v.to_str().unwrap().parse().unwrap());
        let body = to_bytes(res.into_body(), 4096).await.unwrap();
        if let Some(len) = len {
            assert_eq!(len, body.len(), "content-length matches the rewritten body");
        }
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"]["request_id"], "req-500");
        assert_eq!(v["error"]["code"], "internal");
        let text = String::from_utf8(body.to_vec()).unwrap();
        for leak in ["SELECT", "secret_table", "/srv/atlas", "password_hash"] {
            assert!(!text.contains(leak), "{leak} leaked: {text}");
        }
    }

    #[tokio::test]
    async fn a_large_error_body_is_passed_on_whole() {
        let big = "x".repeat(100_000);
        let router = with_request_id(Router::new().route(
            "/big",
            get({
                let big = big.clone();
                move || {
                    let big = big.clone();
                    async move {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(serde_json::json!({"error": {"message": big}})),
                        )
                    }
                }
            }),
        ));
        let res = router
            .oneshot(Request::builder().uri("/big").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["error"]["message"].as_str().unwrap().len(), 100_000);
    }

    #[tokio::test]
    async fn non_error_and_non_json_responses_are_left_alone() {
        let router = with_request_id(
            Router::new()
                .route(
                    "/ok",
                    get(|| async { Json(serde_json::json!({"error": {"x": 1}})) }),
                )
                .route(
                    "/text",
                    get(|| async { (StatusCode::BAD_GATEWAY, "plain") }),
                ),
        );
        let body = |r: Response| async { to_bytes(r.into_body(), 1024).await.unwrap() };
        let ok = router
            .clone()
            .oneshot(Request::builder().uri("/ok").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(&body(ok).await[..], br#"{"error":{"x":1}}"#);
        let text = router
            .oneshot(Request::builder().uri("/text").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(&body(text).await[..], b"plain");
    }
}
