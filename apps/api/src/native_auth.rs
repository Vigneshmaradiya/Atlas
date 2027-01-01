//! HTTP layer for native sign-in (ADR 0021): login, refresh, logout, sessions, password change and reset. The rules
//! live in `atlas_identity::native`; this file only reads the request (client address, cookie), writes the cookie and
//! maps errors.
use crate::auth::{AppState, AuthUser, NativeState, RequestId};
use crate::extract::ApiJson;
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_identity::native::{self, ClientCtx, LoginRequest, NativeError};
use axum::{
    extract::{ConnectInfo, FromRequestParts, State},
    http::{header, request::Parts, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use utoipa::ToSchema;

const COOKIE: &str = "atlas_refresh";
const XHR_HEADER: &str = "x-requested-with";

/// Sign-in lockout window: failures count for 15 minutes (`limit_check` in the identity crate).
const LOCKOUT_WINDOW_SECS: u64 = 15 * 60;

pub fn map(e: NativeError) -> ApiError {
    map_in(e, LOCKOUT_WINDOW_SECS)
}

/// `map`, for an endpoint whose limit window is not the sign-in one. A lockout answers 429 `rate_limited` with `Retry-After` set to
/// `window_secs`: the exact remainder is not tracked (the window rolls), so this is the longest it can last, never 0.
pub fn map_in(e: NativeError, window_secs: u64) -> ApiError {
    match e {
        NativeError::InvalidCredentials => ApiError::InvalidCredentials,
        NativeError::Locked => ApiError::RateLimited(window_secs.max(1)),
        NativeError::PasswordChangeRequired => ApiError::PasswordChangeRequired,
        NativeError::MfaRequired => ApiError::MfaRequired,
        NativeError::Policy(m) => ApiError::Validation(m),
        NativeError::Conflict(m) => ApiError::Conflict(m),
        NativeError::InvalidToken => ApiError::Unauthorized,
        NativeError::Unavailable(m) => ApiError::Unavailable(m),
        NativeError::Db(e) => e.into(),
        NativeError::Internal(m) => ApiError::Internal(m),
    }
}

/// What the request says about who is calling: address (for rate limiting), user agent, refresh cookie, request id.
pub struct Client {
    pub ip: String,
    limit_by_ip: bool,
    pub user_agent: Option<String>,
    pub refresh_cookie: Option<String>,
    pub rid: String,
    xhr: bool,
}

impl Client {
    pub fn ctx(&self) -> ClientCtx<'_> {
        ClientCtx {
            ip: &self.ip,
            limit_by_ip: self.limit_by_ip,
            user_agent: self.user_agent.as_deref(),
            request_id: Some(&self.rid),
        }
    }

    /// Cookie-authenticated POSTs must carry a custom header: a cross-site page cannot add one without a CORS
    /// preflight, which this API never grants. A second guard next to `SameSite=Lax`.
    fn require_xhr(&self) -> Result<(), ApiError> {
        if self.xhr {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

/// The caller's address and whether it is worth rate limiting by. With `hops` trusted proxies in front (ATLAS_TRUST_PROXY), the
/// client is the `hops`-th entry from the right of X-Forwarded-For: each proxy appends the address it received from, so entries
/// left of those were written by the client and are never believed. With none, or too short a header, the address is the socket
/// peer, and it only counts when it is not loopback or private (a proxy on the same machine or network would make one address
/// of everybody, so the per-address limit is then skipped; the per-account limit still applies).
fn client_address(
    peer: Option<std::net::IpAddr>,
    forwarded: Option<&str>,
    hops: usize,
) -> (String, bool) {
    if hops > 0 {
        let entries: Vec<&str> = forwarded.unwrap_or("").split(',').map(str::trim).collect();
        if entries.len() >= hops {
            let ip = entries[entries.len() - hops];
            if ip.parse::<std::net::IpAddr>().is_ok() {
                return (ip.to_owned(), true);
            }
        }
    }
    match peer {
        Some(ip) => (ip.to_string(), !is_local(ip)),
        None => ("unknown".into(), false),
    }
}

fn is_local(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        std::net::IpAddr::V6(v) => {
            v.is_loopback()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

impl FromRequestParts<AppState> for Client {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let hops = state.native.trusted_proxies;
        let forwarded = parts
            .headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok());
        let (ip, limit_by_ip) = client_address(peer, forwarded, hops);
        Ok(Self {
            ip,
            limit_by_ip,
            user_agent: parts
                .headers
                .get(header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned),
            refresh_cookie: cookie_value(&parts.headers, COOKIE),
            rid: parts
                .extensions
                .get::<RequestId>()
                .map(|r| r.0.clone())
                .unwrap_or_default(),
            xhr: parts.headers.contains_key(XHR_HEADER),
        })
    }
}

/// `Set-Cookie` for the refresh token: HttpOnly, SameSite=Lax, scoped to the auth routes, Secure on https.
fn set_cookie(n: &NativeState, token: &str, max_age: Option<i64>) -> String {
    let mut c = format!(
        "{COOKIE}={token}; HttpOnly; SameSite=Lax; Path={}",
        n.cookie_path
    );
    if n.secure_cookie {
        c.push_str("; Secure");
    }
    if let Some(m) = max_age {
        c.push_str(&format!("; Max-Age={m}"));
    }
    c
}

fn clear_cookie(n: &NativeState) -> String {
    let mut c = format!(
        "{COOKIE}=; HttpOnly; SameSite=Lax; Path={}; Max-Age=0",
        n.cookie_path
    );
    if n.secure_cookie {
        c.push_str("; Secure");
    }
    c
}

/// The public key access tokens are signed with (JWKS). Public.
pub async fn jwks(State(s): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    Ok((
        [(header::CACHE_CONTROL, "public, max-age=300")],
        Json(n.signer.jwks().clone()),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct LoginBody {
    /// The email address of the account.
    pub email: String,
    pub password: String,
    /// Only for a temporary password: the password to set instead.
    pub new_password: Option<String>,
    /// Keep the sign-in for 30 days (otherwise it ends when the browser closes, at most 12 hours).
    #[serde(default)]
    pub remember: bool,
    /// The organisation's address (slug) when signing in on its own host (ADR 0022). Narrows the lookup to that organisation.
    pub organisation: Option<String>,
    /// The 6-digit code from the authenticator app, or a recovery code, when two-step verification is on (ADR 0047).
    pub code: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SessionUser {
    /// The token's `sub` claim.
    pub subject: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
}

/// A fresh access token. The refresh token travels only in the `atlas_refresh` cookie.
#[derive(Serialize, ToSchema)]
pub struct Session {
    pub access_token: String,
    pub token_type: String,
    /// Seconds until the access token expires.
    pub expires_in: u64,
    pub user: SessionUser,
}

pub(crate) fn respond(n: &NativeState, i: native::Issued) -> impl IntoResponse {
    let cookie = set_cookie(n, &i.refresh_token, i.cookie_max_age);
    let body = Session {
        access_token: i.access_token,
        token_type: "Bearer".into(),
        expires_in: i.expires_in,
        user: SessionUser {
            subject: i.subject,
            email: i.email,
            display_name: i.display_name,
        },
    };
    (
        [
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        Json(body),
    )
}

/// Signs in with email and password (and `code` when two-step verification is on: without it 401 `mfa_required`; a wrong, replayed or
/// used code is the same 401 as a wrong password). 401 with one message for every failure; 429 after repeated failures; 403
/// `password_change_required` when the password is a temporary one (send `new_password` too).
#[utoipa::path(post, path = "/auth/login", operation_id = "auth_login", request_body = LoginBody, responses(
    (status = 200, body = Session), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn login(
    State(s): State<AppState>,
    client: Client,
    ApiJson(b): ApiJson<LoginBody>,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    let req = LoginRequest {
        email: &b.email,
        password: &b.password,
        new_password: b.new_password.as_deref(),
        remember: b.remember,
        organisation: b.organisation.as_deref(),
    };
    let vault = atlas_ai::Vault::from_env().ok();
    let issued = native::login_with_code(
        &s.pool,
        &n.signer,
        req,
        b.code.as_deref(),
        vault.as_ref(),
        &client.ctx(),
    )
    .await
    .map_err(map)?;
    Ok(respond(n, issued))
}

/// Trades the refresh cookie for a new access token and a new cookie (the old token stops working; presenting it again
/// ends the session). 401 when the cookie is missing, expired or revoked. Needs the `X-Requested-With` header.
#[utoipa::path(post, path = "/auth/refresh", operation_id = "auth_refresh", responses(
    (status = 200, body = Session), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn refresh(
    State(s): State<AppState>,
    client: Client,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    client.require_xhr()?;
    let raw = client
        .refresh_cookie
        .as_deref()
        .ok_or(ApiError::Unauthorized)?;
    match native::refresh(&s.pool, &n.signer, raw, &client.ctx()).await {
        Ok(issued) => Ok(respond(n, issued).into_response()),
        // The cookie is dead: clear it so the browser stops sending it.
        Err(NativeError::InvalidToken) => Ok((
            StatusCode::UNAUTHORIZED,
            [(header::SET_COOKIE, clear_cookie(n))],
            Json(serde_json::json!({
            "error": { "code": "unauthorized", "message": "authentication required" } })),
        )
            .into_response()),
        Err(e) => Err(map(e)),
    }
}

/// Ends the current session and clears the cookie. Always 204, even when already signed out.
#[utoipa::path(post, path = "/auth/logout", operation_id = "auth_logout", responses(
    (status = 204, description = "Signed out"), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn logout(
    State(s): State<AppState>,
    client: Client,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    client.require_xhr()?;
    if let Some(raw) = client.refresh_cookie.as_deref() {
        native::logout(&s.pool, raw, &client.ctx())
            .await
            .map_err(map)?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, clear_cookie(n))],
    ))
}

/// Ends every session of the caller, on every device. The access tokens already issued stay valid until they expire (at most 15
/// minutes). Needs the `X-Requested-With` header.
#[utoipa::path(post, path = "/auth/logout-all", operation_id = "auth_logout_all", security(("bearer" = [])), responses(
    (status = 204, description = "All sessions ended"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn logout_all(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    client.require_xhr()?;
    native::logout_all(&s.pool, user.tenant_id, user.user_id, &client.ctx())
        .await
        .map_err(map)?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, clear_cookie(n))],
    ))
}

#[derive(Serialize, ToSchema)]
pub struct SessionView {
    pub id: uuid::Uuid,
    pub created_at: String,
    pub last_used_at: String,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    /// Signed in with "remember me".
    pub remember: bool,
    /// The session making this request.
    pub current: bool,
}

/// The caller's live sessions, most recently used first.
#[utoipa::path(get, path = "/auth/sessions", operation_id = "auth_sessions", security(("bearer" = [])), responses(
    (status = 200, body = Vec<SessionView>), (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn sessions(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
) -> Result<Json<Vec<SessionView>>, ApiError> {
    let current = match client.refresh_cookie.as_deref() {
        Some(raw) => native::session_of(&s.pool, raw, user.user_id)
            .await
            .map_err(map)?,
        None => None,
    };
    let rows = native::sessions(&s.pool, user.tenant_id, user.user_id)
        .await
        .map_err(map)?;
    Ok(Json(
        rows.into_iter()
            .map(|r| SessionView {
                current: Some(r.id) == current,
                id: r.id,
                created_at: r.created_at.to_rfc3339(),
                last_used_at: r.last_used_at.to_rfc3339(),
                user_agent: r.user_agent,
                ip: r.ip,
                remember: r.remember,
            })
            .collect(),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct ChangePasswordBody {
    pub current_password: String,
    pub new_password: String,
}

/// Changes the caller's password (10 to 128 characters, not containing their email or name) and ends their other sessions.
/// 401 when the current password is wrong. Needs the `X-Requested-With` header.
#[utoipa::path(post, path = "/auth/change-password", operation_id = "auth_change_password", security(("bearer" = [])),
    request_body = ChangePasswordBody, responses(
    (status = 204, description = "Changed"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn change_password(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
    ApiJson(b): ApiJson<ChangePasswordBody>,
) -> Result<StatusCode, ApiError> {
    client.require_xhr()?;
    let keep = match client.refresh_cookie.as_deref() {
        Some(raw) => native::session_of(&s.pool, raw, user.user_id)
            .await
            .map_err(map)?,
        None => None,
    };
    native::change_password(
        &s.pool,
        user.tenant_id,
        user.user_id,
        &b.current_password,
        &b.new_password,
        keep,
        &client.ctx(),
    )
    .await
    .map_err(|e| match e {
        // The caller is signed in, so a wrong current password is a refusal of this request, not a missing sign-in.
        NativeError::InvalidCredentials => {
            ApiError::Validation("the current password is not right".into())
        }
        e => map(e),
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct ForgotBody {
    pub email: String,
}

/// Asks for a password reset link. Always 202, whether or not the email has an account (nothing is revealed). Rate limited.
/// Without an email service the link goes to the outbox; an administrator can also copy one from Administration > Users.
#[utoipa::path(post, path = "/auth/forgot-password", operation_id = "auth_forgot_password", request_body = ForgotBody, responses(
    (status = 202, description = "Accepted"), (status = 404, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn forgot_password(
    State(s): State<AppState>,
    client: Client,
    ApiJson(b): ApiJson<ForgotBody>,
) -> Result<StatusCode, ApiError> {
    let n = s.native.as_ref();
    native::forgot(
        &s.pool,
        n.mailer.clone(),
        n.signer.issuer(),
        &n.public_url,
        &b.email,
        &client.ctx(),
    )
    .await
    .map_err(map)?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize, ToSchema)]
pub struct ResetBody {
    pub token: String,
    pub password: String,
}

/// Sets a new password with a reset link's token: once only, within 30 minutes. Ends every session of the person.
/// 422 when the link is not valid or the password is refused.
#[utoipa::path(post, path = "/auth/reset-password", operation_id = "auth_reset_password", request_body = ResetBody, responses(
    (status = 204, description = "Password set"), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reset_password(
    State(s): State<AppState>,
    client: Client,
    ApiJson(b): ApiJson<ResetBody>,
) -> Result<StatusCode, ApiError> {
    native::reset_with_token(
        &s.pool,
        s.native.signer.issuer(),
        &b.token,
        &b.password,
        &client.ctx(),
    )
    .await
    .map_err(|e| match e {
        NativeError::InvalidToken => ApiError::Validation(
            "this reset link is not valid or has expired; ask for a new one".into(),
        ),
        e => map(e),
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct MfaStatus {
    pub enabled: bool,
    pub recovery_codes_left: i64,
}

/// Whether the caller has two-step verification on, and how many recovery codes are left.
#[utoipa::path(get, path = "/auth/mfa", operation_id = "auth_mfa_status", security(("bearer" = [])), responses(
    (status = 200, body = MfaStatus), (status = 401, body = ErrorBody)))]
pub async fn mfa_status(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<MfaStatus>, ApiError> {
    let m = native::mfa_status(&s.pool, user.tenant_id, user.user_id)
        .await
        .map_err(map)?;
    Ok(Json(MfaStatus {
        enabled: m.enabled,
        recovery_codes_left: m.recovery_codes_left,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct MfaEnrolment {
    /// The base32 secret, shown only now.
    pub secret: String,
    /// `otpauth://` link for a QR code.
    pub otpauth_uri: String,
}

fn vault() -> Result<atlas_ai::Vault, ApiError> {
    atlas_ai::Vault::from_env().map_err(|e| ApiError::Unavailable(e.0.into()))
}

/// Starts two-step enrolment: a new secret that does nothing until `/auth/mfa/confirm`. 409 when it is already on, 503 without
/// `ATLAS_SECRETS_KEY`. Needs the `X-Requested-With` header.
#[utoipa::path(post, path = "/auth/mfa/enrol", operation_id = "auth_mfa_enrol", security(("bearer" = [])), responses(
    (status = 200, body = MfaEnrolment), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn mfa_enrol(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
) -> Result<impl IntoResponse, ApiError> {
    client.require_xhr()?;
    let e = native::mfa_enrol(
        &s.pool,
        &vault()?,
        user.tenant_id,
        user.user_id,
        Some(&client.rid),
    )
    .await
    .map_err(map)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(MfaEnrolment {
            secret: e.secret,
            otpauth_uri: e.otpauth_uri,
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct MfaCodeBody {
    pub code: String,
}

#[derive(Serialize, ToSchema)]
pub struct MfaRecoveryCodes {
    /// Ten single-use codes, shown only now.
    pub recovery_codes: Vec<String>,
}

/// A caller who is signed in and gave a wrong code is refused this request (422), not signed out (401).
fn code_refused(e: NativeError) -> ApiError {
    match e {
        NativeError::InvalidCredentials => {
            ApiError::invalid("code", "That code is not right, or was already used")
        }
        e => map(e),
    }
}

/// Turns two-step verification on with the first code from the app, and returns the recovery codes once. Rate limited.
#[utoipa::path(post, path = "/auth/mfa/confirm", operation_id = "auth_mfa_confirm", security(("bearer" = [])), request_body = MfaCodeBody, responses(
    (status = 200, body = MfaRecoveryCodes), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 429, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn mfa_confirm(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
    ApiJson(b): ApiJson<MfaCodeBody>,
) -> Result<impl IntoResponse, ApiError> {
    client.require_xhr()?;
    let keep = match client.refresh_cookie.as_deref() {
        Some(raw) => native::session_of(&s.pool, raw, user.user_id)
            .await
            .map_err(map)?,
        None => None,
    };
    let codes = native::mfa_confirm(
        &s.pool,
        &vault()?,
        user.tenant_id,
        user.user_id,
        &b.code,
        keep,
        &client.ctx(),
    )
    .await
    .map_err(code_refused)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(MfaRecoveryCodes {
            recovery_codes: codes,
        }),
    ))
}

/// Turns two-step verification off. Needs a current code or an unused recovery code. Rate limited.
#[utoipa::path(post, path = "/auth/mfa/disable", operation_id = "auth_mfa_disable", security(("bearer" = [])), request_body = MfaCodeBody, responses(
    (status = 204, description = "Turned off"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 429, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn mfa_disable(
    State(s): State<AppState>,
    user: AuthUser,
    client: Client,
    ApiJson(b): ApiJson<MfaCodeBody>,
) -> Result<StatusCode, ApiError> {
    client.require_xhr()?;
    native::mfa_disable(
        &s.pool,
        &vault()?,
        user.tenant_id,
        user.user_id,
        &b.code,
        &client.ctx(),
    )
    .await
    .map_err(code_refused)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn a_lockout_is_a_429_with_retry_after() {
        let res = map(NativeError::Locked).into_response();
        assert_eq!(res.status(), axum::http::StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(res.headers()["retry-after"], "900");
        let hourly = map_in(NativeError::Locked, 3600).into_response();
        assert_eq!(hourly.headers()["retry-after"], "3600");
    }

    #[test]
    fn client_address_believes_only_the_trusted_hops() {
        let peer = Some("10.1.2.3".parse().unwrap());
        // No trusted proxy: the header is ignored, and a private peer is not worth limiting by.
        assert_eq!(
            client_address(peer, Some("6.6.6.6"), 0),
            ("10.1.2.3".into(), false)
        );
        // One trusted proxy appended the real client last; a spoofed first entry is ignored.
        assert_eq!(
            client_address(peer, Some("6.6.6.6, 203.0.113.9"), 1),
            ("203.0.113.9".into(), true)
        );
        // Two (Caddy then Next): the client is second from the right.
        assert_eq!(
            client_address(peer, Some("203.0.113.9, 172.18.0.2"), 2),
            ("203.0.113.9".into(), true)
        );
        // A header that is too short or not an address falls back to the peer.
        assert!(!client_address(peer, Some("203.0.113.9"), 2).1);
        assert!(!client_address(peer, Some("not-an-ip"), 1).1);
        // A public peer with nothing in front is the client.
        assert_eq!(
            client_address(Some("198.51.100.4".parse().unwrap()), None, 0),
            ("198.51.100.4".into(), true)
        );
        assert!(!client_address(None, None, 0).1);
    }

    #[test]
    fn cookie_is_found_among_others() {
        let mut h = HeaderMap::new();
        h.append(
            header::COOKIE,
            "a=1; atlas_refresh=tok; b=2".parse().unwrap(),
        );
        assert_eq!(cookie_value(&h, COOKIE).as_deref(), Some("tok"));
        assert_eq!(cookie_value(&h, "missing"), None);
    }
}
