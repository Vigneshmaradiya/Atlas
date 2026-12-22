//! Signed webhooks (ADR 0011): tenants register endpoints, public outbox events fan out to one delivery per matching
//! endpoint, and a send loop delivers them with an HMAC signature, its own retry clock and outbound-address checks.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_reliability::Event;
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::{PgConnection, PgPool};
use std::net::IpAddr;
use std::time::Duration;
use utoipa::ToSchema;
use uuid::Uuid;

/// Column list as a literal, so queries stay compile-time strings (sqlx refuses runtime-built SQL).
macro_rules! cols {
    () => {
        "id, url, description, event_types, active, consecutive_failures, created_at, updated_at"
    };
}

/// The events that may leave Atlas. Internal events (`stock.moved`, `stock.recheck`) are not here, so no endpoint can ask for them.
pub const EVENTS: [&str; 3] = [
    "purchase_order.approved",
    "goods_receipt.posted",
    "goods_receipt.reversed",
];
/// Seconds to wait after the 1st, 2nd, ... failed attempt. After the last one the delivery is `failed`.
const BACKOFF: [i64; 5] = [60, 300, 1800, 7200, 21600];
/// An endpoint that fails this many deliveries in a row is switched off.
const DISABLE_AFTER: i32 = 20;
const TIMEOUT: Duration = Duration::from_secs(5);
const BATCH: i64 = 50;

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Endpoint {
    pub id: Uuid,
    pub url: String,
    pub description: Option<String>,
    pub event_types: Vec<String>,
    pub active: bool,
    pub consecutive_failures: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// The endpoint and, this once, its signing secret.
#[derive(Debug, Serialize, ToSchema)]
pub struct WithSecret {
    pub endpoint: Endpoint,
    /// Shown only now (creation or rotation). Store it; it cannot be read again.
    pub secret: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewEndpoint {
    /// `https://...` (plain http only on a development machine).
    pub url: String,
    pub description: Option<String>,
    /// Which events to send, from the published list.
    pub event_types: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EndpointPatch {
    pub url: Option<String>,
    pub description: Option<String>,
    pub event_types: Option<Vec<String>>,
    /// Switching an endpoint back on also clears its failure count.
    pub active: Option<bool>,
    /// Replaces the secret at once; the new one is returned once.
    pub rotate_secret: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Delivery {
    pub id: Uuid,
    pub endpoint_id: Uuid,
    pub event_id: Uuid,
    pub event_type: String,
    /// `pending`, `succeeded` or `failed`.
    pub status: String,
    pub attempts: i32,
    pub next_attempt_at: DateTime<Utc>,
    pub response_status: Option<i32>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub delivered_at: Option<DateTime<Utc>>,
}

/// Development switch: lets endpoints use plain http and loopback addresses (a local receiver, the tests).
#[derive(Debug, Clone, Copy, Default)]
pub struct Local(pub bool);

impl Local {
    pub fn from_env() -> Self {
        Local(std::env::var("ATLAS_WEBHOOKS_ALLOW_HTTP").is_ok_and(|v| v == "1"))
    }
}

/// `t=<unix seconds>,v1=<hex HMAC-SHA256(secret, "<t>.<body>")>`. The timestamp is signed so a receiver can refuse replays.
pub fn signature(secret: &str, timestamp: i64, body: &str) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac takes any key length");
    mac.update(format!("{timestamp}.{body}").as_bytes());
    let hex: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("t={timestamp},v1={hex}")
}

/// Whether a destination address is a normal public one. Loopback, private, link-local (cloud metadata is 169.254.169.254),
/// unspecified, multicast and carrier-grade NAT ranges are refused.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            !(a.is_loopback()
                || a.is_private()
                || a.is_link_local()
                || a.is_unspecified()
                || a.is_multicast()
                || a.is_broadcast()
                || (o[0] == 100 && (64..128).contains(&o[1])))
        }
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = a.segments();
            !(a.is_loopback()
                || a.is_unspecified()
                || a.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80) // link local
        }
    }
}

fn check_url(url: &str, local: Local) -> Result<(), ApiError> {
    let u = reqwest::Url::parse(url).map_err(|_| bad("url is not a valid address"))?;
    if url.len() > 2000 || !u.username().is_empty() || u.password().is_some() {
        return Err(bad(
            "url must be at most 2000 characters and carry no credentials",
        ));
    }
    match u.scheme() {
        "https" => {}
        "http" if local.0 => {}
        _ => return Err(bad("url must start with https://")),
    }
    if u.host_str().is_none() {
        return Err(bad("url needs a host"));
    }
    Ok(())
}

fn check_events(types: &[String]) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for t in types {
        if !EVENTS.contains(&t.as_str()) {
            return Err(bad(format!(
                "unknown event {t}; choose from {}",
                EVENTS.join(", ")
            )));
        }
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    if out.is_empty() {
        return Err(bad("choose at least one event"));
    }
    Ok(out)
}

fn check_description(d: &Option<String>) -> Result<Option<String>, ApiError> {
    let d = d.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if d.is_some_and(|s| s.chars().count() > 200) {
        return Err(bad("description is at most 200 characters"));
    }
    Ok(d.map(str::to_string))
}

fn new_secret() -> String {
    format!(
        "whsec_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    )
}

pub async fn create_endpoint(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewEndpoint,
    local: Local,
) -> Result<WithSecret, ApiError> {
    check_url(&input.url, local)?;
    let events = check_events(&input.event_types)?;
    let description = check_description(&input.description)?;
    let secret = new_secret();
    let endpoint: Endpoint = sqlx::query_as(concat!("INSERT INTO webhook_endpoints (tenant_id, url, description, event_types, secret, created_by) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING ", cols!()))
    .bind(&input.url)
    .bind(&description)
    .bind(&events)
    .bind(&secret)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    // Never the secret in the audit entry.
    actor
        .record(
            c,
            "webhook_endpoint.created",
            "webhook_endpoint",
            endpoint.id,
            json!({ "url": endpoint.url, "events": events }),
        )
        .await?;
    Ok(WithSecret {
        endpoint,
        secret: Some(secret),
    })
}

pub async fn list_endpoints(c: &mut PgConnection) -> Result<Vec<Endpoint>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        cols!(),
        " FROM webhook_endpoints ORDER BY created_at, id"
    ))
    .fetch_all(c)
    .await?)
}

pub async fn update_endpoint(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: EndpointPatch,
    local: Local,
) -> Result<WithSecret, ApiError> {
    if let Some(u) = &patch.url {
        check_url(u, local)?;
    }
    let events = patch.event_types.as_deref().map(check_events).transpose()?;
    let description = check_description(&patch.description)?;
    let secret = patch.rotate_secret.unwrap_or(false).then(new_secret);
    let endpoint: Option<Endpoint> = sqlx::query_as(concat!("UPDATE webhook_endpoints SET url = COALESCE($2, url), description = COALESCE($3, description), event_types = COALESCE($4, event_types), active = COALESCE($5, active), secret = COALESCE($6, secret), consecutive_failures = CASE WHEN $5 IS TRUE THEN 0 ELSE consecutive_failures END, updated_at = now() WHERE id = $1 RETURNING ", cols!()))
    .bind(id)
    .bind(&patch.url)
    .bind(&description)
    .bind(&events)
    .bind(patch.active)
    .bind(&secret)
    .fetch_optional(&mut *c)
    .await?;
    let endpoint = endpoint.ok_or(ApiError::NotFound("webhook endpoint not found"))?;
    let action = if secret.is_some() {
        "webhook_endpoint.secret_rotated"
    } else {
        "webhook_endpoint.updated"
    };
    actor
        .record(
            c,
            action,
            "webhook_endpoint",
            id,
            json!({ "url": endpoint.url, "events": endpoint.event_types, "active": endpoint.active }),
        )
        .await?;
    Ok(WithSecret { endpoint, secret })
}

/// The newest deliveries of one endpoint.
pub async fn list_deliveries(
    c: &mut PgConnection,
    endpoint_id: Uuid,
) -> Result<Vec<Delivery>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, endpoint_id, event_id, event_type, status, attempts, next_attempt_at, response_status, last_error, created_at, delivered_at
           FROM webhook_deliveries WHERE endpoint_id = $1 ORDER BY created_at DESC, id LIMIT 100",
    )
    .bind(endpoint_id)
    .fetch_all(c)
    .await?)
}

/// Puts a failed delivery back in the queue (same body, fresh attempts).
pub async fn retry_delivery(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    let n = sqlx::query(
        "UPDATE webhook_deliveries SET status = 'pending', attempts = 0, next_attempt_at = now(), last_error = NULL
          WHERE id = $1 AND status = 'failed'",
    )
    .bind(id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ApiError::Conflict(
            "only a failed delivery can be sent again".into(),
        ));
    }
    actor
        .record(
            c,
            "webhook_delivery.retried",
            "webhook_delivery",
            id,
            json!({}),
        )
        .await?;
    Ok(())
}

/// What an outsider sees of an outbox event, or `None` when the event is internal.
fn envelope(event: &Event, now: DateTime<Utc>) -> Option<Value> {
    if !EVENTS.contains(&event.event_type.as_str()) {
        return None;
    }
    let mut data = event.payload.as_object().cloned().unwrap_or_default();
    data.insert(
        format!("{}_id", event.aggregate_type),
        json!(event.aggregate_id),
    );
    Some(json!({ "id": event.id, "type": event.event_type, "created_at": now, "data": data }))
}

/// Writes one pending delivery per active endpoint that wants this event. Idempotent: the outbox is at-least-once.
pub async fn fan_out(c: &mut PgConnection, event: &Event) -> Result<(), ApiError> {
    let Some(body) = envelope(event, Utc::now()) else {
        return Ok(());
    };
    sqlx::query(
        "INSERT INTO webhook_deliveries (tenant_id, endpoint_id, event_id, event_type, payload)
         SELECT tenant_id, id, $1, $2, $3 FROM webhook_endpoints WHERE active AND $2 = ANY(event_types)
         ON CONFLICT (endpoint_id, event_id) DO NOTHING",
    )
    .bind(event.id)
    .bind(&event.event_type)
    .bind(body)
    .execute(c)
    .await?;
    Ok(())
}

/// Sends every delivery that is due (up to a batch). Returns how many were attempted. Run it from the worker loop.
pub async fn send_due(pool: &PgPool, local: Local) -> Result<usize, ApiError> {
    // As the worker role this can only see WHICH deliveries are due; each one is then handled as its own tenant.
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await?;
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT tenant_id, id FROM webhook_deliveries WHERE status = 'pending' AND next_attempt_at <= now()
          ORDER BY next_attempt_at LIMIT $1",
    )
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let mut sent = 0;
    for (tenant, id) in due {
        match send_one(pool, tenant, id, local).await {
            Ok(true) => sent += 1,
            Ok(false) => {}
            Err(e) => {
                tracing::error!(error = ?e, delivery = %id, "webhook delivery bookkeeping failed")
            }
        }
    }
    Ok(sent)
}

async fn send_one(pool: &PgPool, tenant: Uuid, id: Uuid, local: Local) -> Result<bool, ApiError> {
    let mut tx = begin_tenant(pool, tenant).await?;
    // The row lock keeps a second worker from sending the same delivery while this one waits for the receiver.
    let row: Option<(Uuid, Value, i32, String, String, bool)> = sqlx::query_as(
        "SELECT d.endpoint_id, d.payload, d.attempts, e.url, e.secret, e.active
           FROM webhook_deliveries d JOIN webhook_endpoints e ON e.id = d.endpoint_id AND e.tenant_id = d.tenant_id
          WHERE d.id = $1 AND d.status = 'pending' AND d.next_attempt_at <= now()
            FOR UPDATE OF d SKIP LOCKED",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((endpoint, payload, attempts, url, secret, active)) = row else {
        return Ok(false);
    };
    if !active {
        sqlx::query("UPDATE webhook_deliveries SET status = 'failed', last_error = 'endpoint is switched off' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(false);
    }
    let body = payload.to_string();
    let outcome = post(
        &url,
        &secret,
        id,
        &payload["id"],
        &payload["type"],
        &body,
        local,
    )
    .await;
    let attempts = attempts + 1;
    match outcome {
        Ok(status) => {
            sqlx::query(
                "UPDATE webhook_deliveries SET status = 'succeeded', attempts = $2, response_status = $3, last_error = NULL, delivered_at = now() WHERE id = $1",
            )
            .bind(id)
            .bind(attempts)
            .bind(i32::from(status))
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE webhook_endpoints SET consecutive_failures = 0 WHERE id = $1 AND consecutive_failures > 0")
                .bind(endpoint)
                .execute(&mut *tx)
                .await?;
        }
        Err((status, error)) => {
            let wait = BACKOFF.get(attempts as usize - 1).copied();
            sqlx::query(
                "UPDATE webhook_deliveries SET attempts = $2, response_status = $3, last_error = $4,
                    status = CASE WHEN $5::bigint IS NULL THEN 'failed' ELSE 'pending' END,
                    next_attempt_at = now() + make_interval(secs => COALESCE($5, 0)) WHERE id = $1",
            )
            .bind(id)
            .bind(attempts)
            .bind(status.map(i32::from))
            .bind(&error)
            .bind(wait)
            .execute(&mut *tx)
            .await?;
            let off: Option<bool> = sqlx::query_scalar(
                "UPDATE webhook_endpoints SET consecutive_failures = consecutive_failures + 1,
                    active = active AND consecutive_failures + 1 < $2
                  WHERE id = $1 RETURNING NOT active",
            )
            .bind(endpoint)
            .bind(DISABLE_AFTER)
            .fetch_optional(&mut *tx)
            .await?;
            if off == Some(true) {
                atlas_audit::record(
                    &mut tx,
                    atlas_audit::Entry {
                        actor: None,
                        action: "webhook_endpoint.switched_off",
                        entity_type: "webhook_endpoint",
                        entity_id: Some(endpoint),
                        request_id: None,
                        metadata: json!({ "after_failures": DISABLE_AFTER }),
                    },
                )
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(true)
}

/// One HTTP attempt. `Ok` is a 2xx status; `Err` carries the status (when there was a response) and a short reason.
async fn post(
    url: &str,
    secret: &str,
    delivery: Uuid,
    event_id: &Value,
    event_type: &Value,
    body: &str,
    local: Local,
) -> Result<u16, (Option<u16>, String)> {
    let fail = |m: String| (None, m);
    let u = reqwest::Url::parse(url).map_err(|_| fail("stored url is not valid".into()))?;
    if !(u.scheme() == "https" || (u.scheme() == "http" && local.0)) {
        return Err(fail("url scheme is not allowed".into()));
    }
    let host = u
        .host_str()
        .ok_or_else(|| fail("url has no host".into()))?
        .to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    // Resolve here and connect to exactly these addresses, so the check and the connection cannot see different DNS answers.
    let addrs: Vec<_> =
        tokio::time::timeout(TIMEOUT, tokio::net::lookup_host((host.as_str(), port)))
            .await
            .map_err(|_| fail("name lookup timed out".into()))?
            .map_err(|e| fail(format!("name lookup failed: {e}")))?
            .collect();
    if addrs.is_empty() {
        return Err(fail("host has no address".into()));
    }
    if !local.0 && addrs.iter().any(|a| !is_public(a.ip())) {
        return Err(fail("host resolves to a non-public address".into()));
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .resolve_to_addrs(&host, &addrs)
        .build()
        .map_err(|e| fail(e.to_string()))?;
    let now = Utc::now().timestamp();
    let res = client
        .post(u)
        .header("content-type", "application/json")
        .header("user-agent", "Atlas-Webhooks/1")
        .header("atlas-signature", signature(secret, now, body))
        .header("atlas-event-id", event_id.as_str().unwrap_or_default())
        .header("atlas-event-type", event_type.as_str().unwrap_or_default())
        .header("atlas-delivery-id", delivery.to_string())
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| {
            fail(if e.is_timeout() {
                "timed out".into()
            } else {
                "could not connect".into()
            })
        })?;
    let status = res.status().as_u16();
    if res.status().is_success() {
        return Ok(status);
    }
    let mut res = res;
    let snippet = res.chunk().await.ok().flatten().map(|b| {
        String::from_utf8_lossy(&b)
            .chars()
            .take(500)
            .collect::<String>()
    });
    Err((
        Some(status),
        format!(
            "receiver answered {status}{}",
            snippet.map(|s| format!(": {s}")).unwrap_or_default()
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_is_stable_and_covers_time_and_body() {
        let a = signature("k", 1, "{}");
        assert_eq!(a, signature("k", 1, "{}"));
        assert_ne!(a, signature("k", 2, "{}"));
        assert_ne!(a, signature("k", 1, "{ }"));
        assert_ne!(a, signature("j", 1, "{}"));
        assert!(a.starts_with("t=1,v1=") && a.len() == "t=1,v1=".len() + 64);
    }

    #[test]
    fn internal_addresses_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "93.184.216.34", "2606:4700:4700::1111"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }
}
