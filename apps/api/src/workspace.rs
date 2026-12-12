//! HTTP layer for the user's workspace (ADR 0039): global search and the one-call summary behind Home. Both answer
//! only with what the caller's permissions allow; everything else is left out (`null`), not an error.
use crate::auth::{AppState, AuthUser};
use crate::extract::ApiQuery;
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_search::Results;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchParams {
    /// 2-80 characters: matched against numbers, codes, SKUs and names.
    pub q: String,
}

/// Documents and master data matching `q`, grouped by kind, at most 5 per kind, only kinds the caller may read (each kind
/// needs the same read permission as its list).
#[utoipa::path(get, path = "/search", operation_id = "global_search", security(("bearer" = [])), params(SearchParams), responses(
    (status = 200, body = Results), (status = 401, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn search(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<SearchParams>,
) -> Result<Json<Results>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_search::search(&mut tx, &user.permissions, &p.q).await?,
    ))
}

/// The counts Home shows. A count is `null` when the caller lacks the permission behind it.
#[derive(Debug, Serialize, ToSchema)]
pub struct HomeSummary {
    pub po_draft: Option<i64>,
    pub po_approved: Option<i64>,
    pub po_partially_received: Option<i64>,
    pub po_received: Option<i64>,
    pub po_cancelled: Option<i64>,
    /// Purchase orders the caller can decide now (`purchase_order.approve`), eligible among the oldest 200 open drafts; may undercount when more than 200 drafts are open.
    pub approvals_waiting: Option<i64>,
    pub requisitions_submitted: Option<i64>,
    pub sales_orders_confirmed: Option<i64>,
    pub sales_orders_partially_delivered: Option<i64>,
    pub quotations_sent: Option<i64>,
    pub invoices_draft: Option<i64>,
    pub invoices_posted: Option<i64>,
    /// Posted invoices with an open balance past their due date.
    pub invoices_overdue: Option<i64>,
    pub low_stock: Option<i64>,
    /// Components of open production orders that stock does not cover.
    pub production_shortages: Option<i64>,
    pub unread_notifications: i64,
}

/// One call for every figure on Home, so the page needs a handful of requests instead of twenty. Each figure follows
/// the permission of its own list.
#[utoipa::path(get, path = "/home/summary", operation_id = "home_summary", security(("bearer" = [])), responses(
    (status = 200, body = HomeSummary), (status = 401, body = ErrorBody)))]
pub async fn home_summary(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<HomeSummary>, ApiError> {
    let can = |p: &str| user.permissions.contains(p);
    let mut tx = s.tenant_tx(&user).await?;
    let mut h = HomeSummary {
        po_draft: None,
        po_approved: None,
        po_partially_received: None,
        po_received: None,
        po_cancelled: None,
        approvals_waiting: None,
        requisitions_submitted: None,
        sales_orders_confirmed: None,
        sales_orders_partially_delivered: None,
        quotations_sent: None,
        invoices_draft: None,
        invoices_posted: None,
        invoices_overdue: None,
        low_stock: None,
        production_shortages: None,
        unread_notifications: atlas_notifications::unread_count(&mut tx, user.user_id).await?,
    };
    if can("purchase_order.read") {
        let r: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status = 'draft'), count(*) FILTER (WHERE status = 'approved'),
                    count(*) FILTER (WHERE status = 'partially_received'), count(*) FILTER (WHERE status = 'received'),
                    count(*) FILTER (WHERE status = 'cancelled') FROM purchase_orders",
        )
        .fetch_one(&mut *tx)
        .await?;
        (
            h.po_draft,
            h.po_approved,
            h.po_partially_received,
            h.po_received,
            h.po_cancelled,
        ) = (Some(r.0), Some(r.1), Some(r.2), Some(r.3), Some(r.4));
    }
    if can("purchase_order.approve") {
        // Eligible among the oldest 200 open drafts only (ADR 0054): the exact count costs 4 queries per draft.
        h.approvals_waiting =
            Some(atlas_procurement::approvals::waiting_count(&mut tx, user.user_id, 200).await?);
    }
    if can("requisition.read") {
        h.requisitions_submitted = Some(
            sqlx::query_scalar(
                "SELECT count(*) FROM purchase_requisitions WHERE status = 'submitted'",
            )
            .fetch_one(&mut *tx)
            .await?,
        );
    }
    if can("sales_order.read") {
        let r: (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status = 'confirmed'), count(*) FILTER (WHERE status = 'partially_delivered') FROM sales_orders",
        )
        .fetch_one(&mut *tx)
        .await?;
        (h.sales_orders_confirmed, h.sales_orders_partially_delivered) = (Some(r.0), Some(r.1));
    }
    if can("quotation.read") {
        h.quotations_sent = Some(
            sqlx::query_scalar("SELECT count(*) FROM quotations WHERE status = 'sent'")
                .fetch_one(&mut *tx)
                .await?,
        );
    }
    if can("finance.read") {
        let r: (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE status = 'draft'), count(*) FILTER (WHERE status = 'posted'),
                    count(*) FILTER (WHERE status = 'posted' AND due_date < current_date
                        AND total > (SELECT COALESCE(sum(a.amount), 0) FROM payment_allocations a
                              JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
                             WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted'))
               FROM supplier_invoices i",
        )
        .fetch_one(&mut *tx)
        .await?;
        (h.invoices_draft, h.invoices_posted, h.invoices_overdue) =
            (Some(r.0), Some(r.1), Some(r.2));
    }
    if can("stock.read") {
        h.low_stock = Some(atlas_inventory::list_low_stock(&mut tx).await?.len() as i64);
    }
    if can("production_order.read") {
        h.production_shortages = Some(
            atlas_manufacturing::shortages(&mut tx, &atlas_manufacturing::ShortageParams::default())
                .await?
                .len() as i64,
        );
    }
    Ok(Json(h))
}
