//! Partner network (ADR 0026): company-to-company links, and a small document exchange between organisations.
//! Callers pass a connection that is already inside a tenant transaction (`atlas_database::begin_tenant`); the only code
//! that crosses organisations is the SECURITY DEFINER functions in migration 0053 and the sender-side insert into
//! `partner_messages`, both guarded by the database, not by this crate.
pub mod incoming;
pub mod messages;

use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub(crate) const TENANT: &str = "NULLIF(current_setting('app.tenant_id', true), '')::uuid";
const HASH: &str = "encode(sha256(convert_to($1, 'UTF8')), 'hex')";

/// Audited: every `format!` that reaches this builds SQL only from the constants in this crate (the tenant expression, the token
/// hash expression, fixed table and column names chosen by a `match`); values always go through `bind`.
pub(crate) fn sql(s: String) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(s)
}

pub(crate) fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

/// Maps the database's own refusals (migration 0053 error codes, unique indexes) to API errors. Nothing here says
/// whether a token exists: wrong, used, revoked and declined are all "not found".
pub(crate) fn map_db(e: sqlx::Error) -> ApiError {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("PA001") => ApiError::NotFound("invitation"),
        Some("PA002") => {
            ApiError::Conflict("This invitation has expired. Ask the sender for a new one.".into())
        }
        Some("PA003") => bad("This invitation was sent by your own organisation."),
        Some("PA004") => ApiError::NotFound("connection"),
        Some("23505") => {
            ApiError::Conflict("That record, or that organisation, is already connected.".into())
        }
        _ => e.into(),
    }
}

/// One side's view of a relationship. `local_kind` is what the other organisation is to us.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PartnerLink {
    pub id: Uuid,
    pub link_key: Uuid,
    /// `outgoing`: we sent the invitation. `incoming`: we accepted one.
    pub direction: String,
    /// `supplier` or `customer`: what the other organisation is to us.
    pub local_kind: String,
    /// Our supplier or customer record for them.
    pub party_id: Uuid,
    pub party_name: String,
    /// The connected organisation's name (empty until accepted).
    pub counterparty_name: Option<String>,
    /// Where the invitation was sent.
    pub counterparty_email: Option<String>,
    /// invited, active, declined, revoked or expired.
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub accepted_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
}

const LINK_SELECT: &str = "SELECT l.id, l.link_key, l.direction, l.local_kind, COALESCE(l.supplier_id, l.customer_id) AS party_id,
       COALESCE(s.name, c.name) AS party_name, l.counterparty_name, l.counterparty_email,
       CASE WHEN l.status = 'invited' AND l.expires_at < now() THEN 'expired' ELSE l.status END AS status,
       l.created_at, l.accepted_at, l.expires_at
  FROM partner_links l
  LEFT JOIN suppliers s ON s.tenant_id = l.tenant_id AND s.id = l.supplier_id
  LEFT JOIN customers c ON c.tenant_id = l.tenant_id AND c.id = l.customer_id";

pub async fn list_links(c: &mut PgConnection) -> Result<Vec<PartnerLink>, ApiError> {
    Ok(sqlx::query_as(crate::sql(format!(
        "{LINK_SELECT} ORDER BY l.created_at DESC, l.id"
    )))
    .fetch_all(c)
    .await?)
}

pub(crate) async fn link_by_id(c: &mut PgConnection, id: Uuid) -> Result<PartnerLink, ApiError> {
    sqlx::query_as(crate::sql(format!("{LINK_SELECT} WHERE l.id = $1")))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("connection"))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PartnerInviteInput {
    /// `supplier` (invite one of our suppliers; we are the buyer) or `customer` (invite one of our customers).
    pub kind: String,
    /// The supplier or customer record.
    pub party_id: Uuid,
    /// Where to send the invitation.
    pub email: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PartnerInvitation {
    pub link: PartnerLink,
    /// `/partner/accept?token=...`, shown once; only a hash is stored, so inviting again makes a new link.
    pub path: String,
    /// The full link on Atlas's own address (not an organisation's address, where sign-in is limited to that organisation).
    pub url: String,
}

fn email_ok(raw: &str) -> Result<String, ApiError> {
    let e = raw.trim().to_lowercase();
    let ok = e.len() <= 254
        && !e.contains(char::is_whitespace)
        && e.split_once('@').is_some_and(|(l, d)| {
            !l.is_empty()
                && !d.contains('@')
                && d.contains('.')
                && !d.starts_with('.')
                && !d.ends_with('.')
        });
    if ok {
        Ok(e)
    } else {
        Err(bad("enter a valid email address"))
    }
}

/// 244 random bits from the operating system (two v4 UUIDs), the same way as every other Atlas token.
fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// Starts (or renews) an invitation to one of our suppliers or customers and queues the email. Inviting someone who is
/// already invited makes a fresh link and expiry; inviting someone already connected is a conflict.
pub async fn invite(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: PartnerInviteInput,
    public_url: &str,
) -> Result<PartnerInvitation, ApiError> {
    let (table, column) = match input.kind.as_str() {
        "supplier" => ("suppliers", "supplier_id"),
        "customer" => ("customers", "customer_id"),
        _ => return Err(bad("kind must be supplier or customer")),
    };
    let email = email_ok(&input.email)?;
    let party: Option<String> = sqlx::query_scalar(crate::sql(format!(
        "SELECT name FROM {table} WHERE id = $1"
    )))
    .bind(input.party_id)
    .fetch_optional(&mut *c)
    .await?;
    let party = party.ok_or(ApiError::NotFound(if table == "suppliers" {
        "supplier"
    } else {
        "customer"
    }))?;
    let open: Option<(Uuid, String)> = sqlx::query_as(crate::sql(format!(
        "SELECT id, status FROM partner_links WHERE {column} = $1 AND status IN ('invited', 'active')"
    )))
    .bind(input.party_id)
    .fetch_optional(&mut *c)
    .await?;
    let token = new_token();
    let id = match open {
        Some((_, status)) if status == "active" => {
            return Err(ApiError::Conflict("This organisation is already connected.".into()))
        }
        Some((id, _)) => {
            sqlx::query(crate::sql(format!(
                "UPDATE partner_links SET token_hash = {HASH}, expires_at = now() + interval '14 days',
                        counterparty_email = $2, invited_by = $3, created_at = now() WHERE id = $4"
            )))
            .bind(&token)
            .bind(&email)
            .bind(actor.user_id)
            .bind(id)
            .execute(&mut *c)
            .await?;
            id
        }
        None => sqlx::query_scalar(crate::sql(format!(
            "INSERT INTO partner_links (tenant_id, link_key, direction, local_kind, {column}, counterparty_email, token_hash,
                                        status, invited_by, expires_at)
             VALUES ({TENANT}, $2, 'outgoing', $3, $4, $5, {HASH}, 'invited', $6, now() + interval '14 days') RETURNING id"
        )))
        .bind(&token)
        .bind(Uuid::new_v4())
        .bind(&input.kind)
        .bind(input.party_id)
        .bind(&email)
        .bind(actor.user_id)
        .fetch_one(&mut *c)
        .await
        .map_err(map_db)?,
    };
    let path = format!("/partner/accept?token={token}");
    let org: String = sqlx::query_scalar(crate::sql(format!(
        "SELECT name FROM tenants WHERE id = {TENANT}"
    )))
    .fetch_one(&mut *c)
    .await?;
    let role = if input.kind == "supplier" {
        "supplier"
    } else {
        "customer"
    };
    sqlx::query(crate::sql(format!(
        "INSERT INTO mail_outbox (tenant_id, to_email, subject, body) VALUES ({TENANT}, $1, $2, $3)"
    )))
    .bind(&email)
    .bind(format!("{org} invites you to connect on Atlas"))
    .bind(format!(
        "{org} has added {party} as a {role} and invites you to connect your organisation on Atlas.\n\nOpen this link to see \
         the invitation (it works once and expires in 14 days):\n{}{path}\n",
        public_url.trim_end_matches('/')
    ))
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "partner.invited",
            "partner_link",
            id,
            serde_json::json!({ "kind": input.kind, "party_id": input.party_id, "email": email }),
        )
        .await?;
    let url = format!("{}{path}", public_url.trim_end_matches('/'));
    Ok(PartnerInvitation {
        link: link_by_id(c, id).await?,
        path,
        url,
    })
}

/// What the accept page shows before anyone signs in.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PartnerPreview {
    pub inviter_name: String,
    /// What the inviting organisation is to you: `buyer` or `supplier`.
    pub inviter_is: String,
    pub invited_email: Option<String>,
    /// What the inviter calls your organisation (their supplier or customer name), to pre-fill sign-up.
    pub invited_as: Option<String>,
    pub expires_at: DateTime<Utc>,
}

/// The invitation behind a token, or `None` for any token that is wrong, used, revoked, declined or expired.
pub async fn preview(
    c: &mut PgConnection,
    token: &str,
) -> Result<Option<PartnerPreview>, ApiError> {
    Ok(sqlx::query_as(crate::sql(format!(
        "SELECT inviter_name, inviter_is, invited_email, invited_as, expires_at FROM partner_invitation_preview({HASH})"
    )))
    .bind(token)
    .fetch_optional(c)
    .await?)
}

/// Says no to an invitation (needs only the token). False when there was nothing to decline.
pub async fn decline(c: &mut PgConnection, token: &str) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar(crate::sql(format!("SELECT partner_decline({HASH})")))
            .bind(token)
            .fetch_one(c)
            .await?,
    )
}

/// A supplier or customer code made from an organisation's name: letters and digits, 12 at most, plus a short random suffix.
fn code_from(name: &str) -> String {
    let base: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect::<String>()
        .to_uppercase();
    let base = if base.is_empty() {
        "PARTNER".to_string()
    } else {
        base
    };
    format!(
        "{base}-{}",
        Uuid::new_v4().simple().to_string()[..5].to_uppercase()
    )
}

/// Accepts an invitation as the organisation of this transaction. `party_id` chooses one of our own records (a customer when
/// the inviter is a buyer, a supplier when the inviter is a supplier); without it a new record named after the inviting
/// organisation is created. Everything happens in this transaction: the record, both links and the audit entries.
pub async fn accept(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    token: &str,
    party_id: Option<Uuid>,
) -> Result<PartnerLink, ApiError> {
    let p = preview(c, token)
        .await?
        .ok_or(ApiError::NotFound("invitation"))?;
    // The inviter is a buyer: they are our customer. The inviter is a supplier: they are our supplier.
    let (table, kind) = if p.inviter_is == "buyer" {
        ("customers", "customer")
    } else {
        ("suppliers", "supplier")
    };
    let party = match party_id {
        Some(id) => {
            let found: bool = sqlx::query_scalar(crate::sql(format!(
                "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1)"
            )))
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
            if !found {
                return Err(ApiError::NotFound(kind));
            }
            id
        }
        None => {
            sqlx::query_scalar(crate::sql(format!(
            "INSERT INTO {table} (tenant_id, code, name) VALUES ({TENANT}, $1, $2) RETURNING id"
        )))
            .bind(code_from(&p.inviter_name))
            .bind(p.inviter_name.chars().take(200).collect::<String>())
            .fetch_one(&mut *c)
            .await?
        }
    };
    if party_id.is_none() {
        actor
            .record(
                c,
                &format!("{kind}.created"),
                kind,
                party,
                serde_json::json!({ "via": "partner_invitation" }),
            )
            .await?;
    }
    let link_id: Uuid = sqlx::query_scalar(crate::sql(format!(
        "SELECT link_id FROM partner_accept({HASH}, $2, $3)"
    )))
    .bind(token)
    .bind(party)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await
    .map_err(map_db)?;
    actor
        .record(
            c,
            "partner.link_accepted",
            "partner_link",
            link_id,
            serde_json::json!({ "counterparty": p.inviter_name, "party_id": party }),
        )
        .await?;
    link_by_id(c, link_id).await
}

/// Ends a connection or withdraws an invitation, for both organisations at once.
pub async fn revoke(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    link_id: Uuid,
) -> Result<PartnerLink, ApiError> {
    let key: Uuid = sqlx::query_scalar("SELECT link_key FROM partner_links WHERE id = $1")
        .bind(link_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("connection"))?;
    sqlx::query("SELECT partner_revoke($1)")
        .bind(key)
        .execute(&mut *c)
        .await
        .map_err(map_db)?;
    actor
        .record(
            c,
            "partner.link_revoked",
            "partner_link",
            link_id,
            serde_json::json!({}),
        )
        .await?;
    link_by_id(c, link_id).await
}

/// The other organisation of one of our active links.
pub(crate) async fn active_by_key(
    c: &mut PgConnection,
    link_key: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    Ok(sqlx::query_scalar("SELECT counterparty_tenant_id FROM partner_links WHERE link_key = $1 AND status = 'active'")
        .bind(link_key)
        .fetch_optional(c)
        .await?)
}
