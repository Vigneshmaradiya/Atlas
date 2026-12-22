//! HTTP layer for the partner network (ADR 0026): authenticate, check permission, open the tenant transaction, call
//! `atlas_partners`, commit, then let the other organisation process what it was sent (in its own transaction, never ours).
use crate::auth::{AppState, AuthUser, RequestId};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_partners::incoming::{
    IncomingConfirmInput, IncomingInvoiceInput, IncomingOrder, IncomingRejectInput,
    IncomingShipInput, IncomingSummary,
};
use atlas_partners::messages::{PartnerSent, PoPartner};
use atlas_partners::{PartnerInvitation, PartnerInviteInput, PartnerLink, PartnerPreview};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// Lets the organisation that was just sent something handle it now. Its own transaction, under its own tenant; a failure
/// here only means the message waits for the next attempt (the recipient's pages retry it).
async fn deliver(s: &AppState, sent: &PartnerSent) {
    if let Err(e) = atlas_partners::messages::process_inbox(&s.pool, sent.recipient).await {
        tracing::warn!(error = %e, "partner message waits for the recipient's next attempt");
    }
}

/// Handles anything waiting for the caller's own organisation (a retry of what `deliver` could not finish).
async fn catch_up(s: &AppState, user: &AuthUser) {
    if let Err(e) = atlas_partners::messages::process_inbox(&s.pool, user.tenant_id).await {
        tracing::warn!(error = %e, "could not process waiting partner messages");
    }
}

/// The caller's connections and invitations, newest first. Needs `partner.read`.
#[utoipa::path(get, path = "/partners/links", operation_id = "list_partner_links", security(("bearer" = [])), responses(
    (status = 200, body = Vec<PartnerLink>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_links(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<PartnerLink>>, ApiError> {
    user.require("partner.read", crate::auth::Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_partners::list_links(&mut tx).await?))
}

/// Invites the organisation behind one of your suppliers or customers and queues the email. The link in the answer is shown
/// once. Needs `partner.write`.
#[utoipa::path(post, path = "/partners/invitations", operation_id = "invite_partner", security(("bearer" = [])), request_body = PartnerInviteInput, responses(
    (status = 201, body = PartnerInvitation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn invite(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<PartnerInviteInput>,
) -> Result<(StatusCode, Json<PartnerInvitation>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner.write",
        crate::auth::Scope::Tenant,
        "partner.invite",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let inv =
        atlas_partners::invite(&mut tx, &actor(&user, &rid), body, &s.native.public_url).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(inv)))
}

/// Ends a connection or withdraws an invitation, for both organisations. Needs `partner.write`.
#[utoipa::path(post, path = "/partners/links/{id}/revoke", operation_id = "revoke_partner_link", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "PartnerLink id")),
    responses((status = 200, body = PartnerLink), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn revoke(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PartnerLink>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner.write",
        crate::auth::Scope::Tenant,
        "partner.revoke",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let link = atlas_partners::revoke(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(link))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TokenQuery {
    /// The token from the invitation link.
    pub token: String,
}

/// Who invites you, for the page behind the link. Public: the token is the credential. 404 for any token that is wrong, used,
/// revoked, declined or expired (the answer is the same for all of them).
#[utoipa::path(get, path = "/partner/invitation", operation_id = "partner_invitation", params(TokenQuery), responses(
    (status = 200, body = PartnerPreview), (status = 404, body = ErrorBody)))]
pub async fn preview(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<TokenQuery>,
) -> Result<Json<PartnerPreview>, ApiError> {
    // The function is the only door: it returns one row for one valid token and reads nothing else.
    let mut c = s.pool.acquire().await?;
    atlas_partners::preview(&mut c, &q.token)
        .await?
        .map(Json)
        .ok_or(ApiError::NotFound("invitation"))
}

#[derive(Deserialize, ToSchema)]
pub struct TokenBody {
    pub token: String,
}

/// Says no to an invitation. Public (the token is the credential). Answers 204 even when there was nothing to decline.
#[utoipa::path(post, path = "/partner/decline", operation_id = "partner_decline", request_body = TokenBody, responses(
    (status = 204)))]
pub async fn decline(
    State(s): State<AppState>,
    ApiJson(b): ApiJson<TokenBody>,
) -> Result<StatusCode, ApiError> {
    let mut c = s.pool.acquire().await?;
    atlas_partners::decline(&mut c, &b.token).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct AcceptBody {
    pub token: String,
    /// Your own customer (when the inviter is a buyer) or supplier (when the inviter is a supplier) record to connect.
    /// Leave out to create one named after the inviting organisation.
    pub party_id: Option<Uuid>,
}

/// Accepts an invitation as the caller's own organisation. Needs `partner.write`. 404 when the token is not valid, 409 when it
/// is already connected.
#[utoipa::path(post, path = "/partner/accept", operation_id = "partner_accept", security(("bearer" = [])), request_body = AcceptBody, responses(
    (status = 200, body = PartnerLink), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn accept(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(b): ApiJson<AcceptBody>,
) -> Result<Json<PartnerLink>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner.write",
        crate::auth::Scope::Tenant,
        "partner.accept",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let link = atlas_partners::accept(&mut tx, &actor(&user, &rid), &b.token, b.party_id).await?;
    tx.commit().await?;
    Ok(Json(link))
}

/// Sends an approved purchase order to its connected supplier. Needs `partner_message.send`. 409 when the order is not approved
/// or the supplier is not connected. Sending again changes nothing.
#[utoipa::path(post, path = "/purchase-orders/{id}/send-to-supplier", operation_id = "send_purchase_order_to_supplier", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PartnerSent), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody)))]
pub async fn send_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PartnerSent>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner_message.send",
        crate::auth::Scope::Tenant,
        "partner.send_order",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sent =
        atlas_partners::messages::send_purchase_order(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    deliver(&s, &sent).await;
    Ok(Json(sent))
}

/// What the supplier has told us about this purchase order: connected or not, sent, confirmed, shipped, invoiced. Needs `partner.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}/partner", operation_id = "get_purchase_order_partner", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PoPartner), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn order_partner(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PoPartner>, ApiError> {
    user.require("partner.read", crate::auth::Scope::Tenant)?;
    catch_up(&s, &user).await;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_partners::messages::po_partner(&mut tx, id).await?,
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct IncomingQuery {
    /// received, confirmed or rejected.
    pub status: Option<String>,
}

/// Purchase orders your customers sent to you, newest first (at most 200). Needs `partner.read`.
#[utoipa::path(get, path = "/incoming-orders", operation_id = "list_incoming_orders", security(("bearer" = [])), params(IncomingQuery), responses(
    (status = 200, body = Vec<IncomingSummary>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_incoming(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<IncomingQuery>,
) -> Result<Json<Vec<IncomingSummary>>, ApiError> {
    user.require("partner.read", crate::auth::Scope::Tenant)?;
    catch_up(&s, &user).await;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_partners::incoming::list(&mut tx, q.status.as_deref()).await?,
    ))
}

/// One incoming order with its lines. Needs `partner.read`.
#[utoipa::path(get, path = "/incoming-orders/{id}", operation_id = "get_incoming_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Incoming order id")),
    responses((status = 200, body = IncomingOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_incoming(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<IncomingOrder>, ApiError> {
    user.require("partner.read", crate::auth::Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_partners::incoming::get(&mut tx, id).await?))
}

/// Confirms an incoming order (quantity and date per line) and tells the buyer. Needs `partner_message.send`.
#[utoipa::path(post, path = "/incoming-orders/{id}/confirm", operation_id = "confirm_incoming_order", security(("bearer" = [])), request_body = IncomingConfirmInput,
    params(("id" = Uuid, Path, description = "Incoming order id")),
    responses((status = 200, body = IncomingOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn confirm(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<IncomingConfirmInput>,
) -> Result<Json<IncomingOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner_message.send",
        crate::auth::Scope::Tenant,
        "incoming_order.confirm",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sent = atlas_partners::incoming::confirm(&mut tx, &actor(&user, &rid), id, b).await?;
    tx.commit().await?;
    refreshed(&s, &user, id, &sent).await
}

/// Rejects an incoming order with a reason and tells the buyer. Needs `partner_message.send`.
#[utoipa::path(post, path = "/incoming-orders/{id}/reject", operation_id = "reject_incoming_order", security(("bearer" = [])), request_body = IncomingRejectInput,
    params(("id" = Uuid, Path, description = "Incoming order id")),
    responses((status = 200, body = IncomingOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reject(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<IncomingRejectInput>,
) -> Result<Json<IncomingOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner_message.send",
        crate::auth::Scope::Tenant,
        "incoming_order.reject",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sent = atlas_partners::incoming::reject(&mut tx, &actor(&user, &rid), id, b).await?;
    tx.commit().await?;
    refreshed(&s, &user, id, &sent).await
}

/// Sends a ship notice for a confirmed order. The buyer sees "Shipped" and a goods receipt suggestion; nothing is received
/// automatically. Needs `partner_message.send`.
#[utoipa::path(post, path = "/incoming-orders/{id}/ship", operation_id = "ship_incoming_order", security(("bearer" = [])), request_body = IncomingShipInput,
    params(("id" = Uuid, Path, description = "Incoming order id")),
    responses((status = 200, body = IncomingOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn ship(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<IncomingShipInput>,
) -> Result<Json<IncomingOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner_message.send",
        crate::auth::Scope::Tenant,
        "incoming_order.ship",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sent = atlas_partners::incoming::ship(&mut tx, &actor(&user, &rid), id, b).await?;
    tx.commit().await?;
    refreshed(&s, &user, id, &sent).await
}

/// Sends an invoice for what was confirmed. The buyer gets a DRAFT supplier invoice matched to their purchase order; it still
/// needs their three-way match and posting. Needs `partner_message.send`.
#[utoipa::path(post, path = "/incoming-orders/{id}/invoice", operation_id = "invoice_incoming_order", security(("bearer" = [])), request_body = IncomingInvoiceInput,
    params(("id" = Uuid, Path, description = "Incoming order id")),
    responses((status = 200, body = IncomingOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<IncomingInvoiceInput>,
) -> Result<Json<IncomingOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "partner_message.send",
        crate::auth::Scope::Tenant,
        "incoming_order.invoice",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let sent = atlas_partners::incoming::invoice(&mut tx, &actor(&user, &rid), id, b).await?;
    tx.commit().await?;
    refreshed(&s, &user, id, &sent).await
}

/// Hands the answer to the buyer (their own transaction) and returns the refreshed order.
async fn refreshed(
    s: &AppState,
    user: &AuthUser,
    id: Uuid,
    sent: &PartnerSent,
) -> Result<Json<IncomingOrder>, ApiError> {
    deliver(s, sent).await;
    let mut tx = s.tenant_tx(user).await?;
    Ok(Json(atlas_partners::incoming::get(&mut tx, id).await?))
}
