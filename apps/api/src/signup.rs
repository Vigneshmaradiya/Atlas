//! HTTP layer for organisations (ADR 0022): public sign-up, the slug check, host -> organisation for the sign-in page, joining by
//! email domain, the Caddy "may I get a certificate for this host" check, and the administrator's Organisation settings.
//! The rules live in `atlas_identity::{native, org}` and `atlas_onboarding::organisation`. The host is only ever used to choose which organisation's sign-in page to show.
use crate::auth::{AppState, AuthUser, NativeState, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::native_auth::{map, respond, Client};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_identity::native::{self, Joined, SignupInput};
use atlas_identity::org;
use atlas_onboarding::organisation::{
    self as settings, DomainView, JoinRequest, OrgSettings, SettingsPatch,
};
use axum::{
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    Extension, Json,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Who may create organisations (`ATLAS_SIGNUP`). Anything unrecognised is `Closed`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SignupMode {
    Open,
    Invite,
    Closed,
}

/// Organisation-related settings read from the environment once (ADR 0022).
pub struct OrgConfig {
    /// `ATLAS_BASE_DOMAIN`: `acme` is served at `acme.<base>`. None disables subdomain addresses.
    pub base_domain: Option<String>,
    /// The host of `ATLAS_PUBLIC_URL`, allowed for certificates besides the base domain.
    pub main_host: Option<String>,
    pub mode: SignupMode,
    pub invite_code: Option<String>,
    pub per_day: i64,
    pub doh_url: String,
    /// Demo mode (ADR 0042).
    pub demo: crate::demo::DemoConfig,
}

impl OrgConfig {
    pub fn from_env(public_url: &str) -> Self {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_lowercase())
                .filter(|v| !v.is_empty())
        };
        let mode = match get("ATLAS_SIGNUP").as_deref() {
            Some("open") => SignupMode::Open,
            Some("invite") => SignupMode::Invite,
            Some("closed") | None => SignupMode::Closed,
            Some(other) => {
                tracing::warn!(
                    "ATLAS_SIGNUP={other:?} is not open, invite or closed: treating it as closed"
                );
                SignupMode::Closed
            }
        };
        let host = public_url
            .split("://")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .and_then(org::normalise_host);
        Self {
            base_domain: get("ATLAS_BASE_DOMAIN").and_then(|b| org::normalise_host(&b)),
            main_host: host,
            mode,
            // Not lower-cased: it is a secret.
            invite_code: std::env::var("ATLAS_SIGNUP_CODE")
                .ok()
                .filter(|v| !v.is_empty()),
            per_day: get("ATLAS_SIGNUP_LIMIT_PER_DAY")
                .and_then(|v| v.parse().ok())
                .unwrap_or(200),
            doh_url: std::env::var("ATLAS_DOH_URL")
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "https://cloudflare-dns.com/dns-query".into()),
            demo: crate::demo::DemoConfig::from_env(),
        }
    }

    /// Email ownership cannot be proven yet (no mailer, ADR 0022), so joining without approval is unavailable.
    pub const AUTO_JOIN_AVAILABLE: bool = false;
}

const RESERVED_DEMO: &str = "that address is reserved; choose another";

/// In demo mode the shared demo organisation's address cannot be claimed by sign-up (ADR 0042): `atlas-api demo adopt` gives it
/// to the organisation the operator seeded.
fn shared_demo_address(s: &AppState, slug: &str) -> bool {
    let d = &s.native.org.demo;
    d.on && d.org_slug == slug
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

#[derive(Serialize, ToSchema)]
pub struct SignupConfig {
    /// Whether the "Create your organisation" page can be used right now.
    pub open: bool,
    /// The request must carry the installation's invitation code.
    pub invite_code_required: bool,
    /// Organisations are served at `<slug>.<base_domain>`; absent when no base domain is configured.
    pub base_domain: Option<String>,
    /// Present only in demo mode (ADR 0042): organisations and visitor accounts are deleted after this many days, and the sign-in page
    /// offers "Try with demo data".
    pub demo_days: Option<i64>,
}

/// Whether sign-up is open here, and the base domain addresses hang off. Public.
#[utoipa::path(get, path = "/signup/config", operation_id = "signup_config", responses((status = 200, body = SignupConfig), (status = 404, body = ErrorBody)))]
pub async fn config(State(s): State<AppState>) -> Result<Json<SignupConfig>, ApiError> {
    let n = s.native.as_ref();
    let first = native::no_organisations(&s.pool).await.map_err(map)?;
    Ok(Json(SignupConfig {
        open: first || n.org.mode != SignupMode::Closed,
        invite_code_required: !first && n.org.mode == SignupMode::Invite,
        base_domain: n.org.base_domain.clone(),
        demo_days: n.org.demo.on.then_some(n.org.demo.days),
    }))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SlugQuery {
    /// The address to check. When absent, one is suggested from `name`.
    pub slug: Option<String>,
    pub name: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SlugAnswer {
    /// The address as it would be stored (lower-cased, trimmed).
    pub slug: String,
    pub available: bool,
    /// Why it cannot be used, in words to show.
    pub reason: Option<String>,
}

/// Checks an address (or suggests one from an organisation name). Public; it only says whether a name is free.
#[utoipa::path(get, path = "/signup/slug-available", operation_id = "slug_available", params(SlugQuery), responses(
    (status = 200, body = SlugAnswer), (status = 404, body = ErrorBody)))]
pub async fn slug_available(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<SlugQuery>,
) -> Result<Json<SlugAnswer>, ApiError> {
    let raw = q
        .slug
        .unwrap_or_else(|| org::suggest_slug(q.name.as_deref().unwrap_or("")));
    let (slug, reason) = match org::validate_slug(&raw) {
        Ok(slug) if shared_demo_address(&s, &slug) => (slug, Some(RESERVED_DEMO.to_string())),
        Ok(slug) => match org::slug_available(&s.pool, &slug).await? {
            true => (slug, None),
            false => (slug, Some("that address is already taken".to_string())),
        },
        Err(why) => (raw.trim().to_lowercase(), Some(why)),
    };
    Ok(Json(SlugAnswer {
        slug,
        available: reason.is_none(),
        reason,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct SignupBody {
    /// 1-200 characters.
    pub organisation: String,
    /// The address, `<slug>.<base domain>`: 3-40 lowercase letters, digits and hyphens.
    pub slug: String,
    /// The first administrator's name.
    pub admin_name: String,
    pub email: String,
    /// 10-128 characters, not containing the email or name.
    pub password: String,
    /// Only when the installation asks for one (`ATLAS_SIGNUP=invite`).
    pub invite_code: Option<String>,
    /// Bots fill this in; people never see it. Must be empty.
    pub website: Option<String>,
}

/// Creates an organisation with its first administrator and signs them in (the session is returned like `/auth/login`), then
/// the web app opens the setup wizard. 404 when sign-up is closed; 409 when the address or email is taken; 429 when this address or
/// the day's limit is used up.
#[utoipa::path(post, path = "/signup", operation_id = "signup", request_body = SignupBody, responses(
    (status = 200, body = crate::native_auth::Session), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn signup(
    State(s): State<AppState>,
    client: Client,
    ApiJson(b): ApiJson<SignupBody>,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    let first = native::no_organisations(&s.pool).await.map_err(map)?;
    let allowed = first
        || match n.org.mode {
            SignupMode::Open => true,
            SignupMode::Invite => {
                matches!((&n.org.invite_code, &b.invite_code), (Some(want), Some(got)) if same(want, got))
            }
            SignupMode::Closed => false,
        };
    if !allowed {
        return Err(ApiError::NotFound("signup"));
    }
    if b.website.as_deref().is_some_and(|w| !w.trim().is_empty()) {
        return Err(ApiError::Validation(
            "could not create the organisation".into(),
        ));
    }
    if shared_demo_address(&s, b.slug.trim().to_lowercase().as_str()) {
        return Err(ApiError::Validation(RESERVED_DEMO.into()));
    }
    // In demo mode every organisation expires, the first too: nobody gets a permanent one by sign-up (ADR 0042). The operator's own
    // is made permanent with `atlas-api demo keep`.
    let demo = n.org.demo.org_limits();
    let input = SignupInput {
        organisation: &b.organisation,
        slug: &b.slug,
        admin_name: &b.admin_name,
        email: &b.email,
        password: &b.password,
    };
    let field = native::invalid_field(&input);
    let issued = native::signup_with(
        &s.pool,
        &n.signer,
        input,
        n.org.per_day,
        demo,
        &client.ctx(),
    )
    .await
    .map_err(|e| match (e, field) {
        // Only a refusal of one of the inputs names a field (not "paused for today").
        (native::NativeError::Policy(m), Some(f)) => ApiError::invalid(f, m),
        (e, _) => crate::native_auth::map_in(e, 3600), // the sign-up limit counts the last hour
    })?;
    Ok(respond(n, issued))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HostQuery {
    /// The host the browser is on, for example `acme.example.com` or `acme.localhost:5173`.
    pub host: String,
}

/// What anyone may know about an organisation before signing in.
#[derive(Serialize, ToSchema)]
pub struct PublicOrganisation {
    pub name: String,
    pub slug: String,
    /// Whether `GET /organisations/{slug}/logo` has a picture.
    pub has_logo: bool,
}

/// Which organisation lives at this host: its name, address and whether it has a logo, for the sign-in page. 404 for the bare base
/// domain and for hosts nobody has. It never authorises anything.
#[utoipa::path(get, path = "/organisations/by-host", operation_id = "organisation_by_host", params(HostQuery), responses(
    (status = 200, body = PublicOrganisation), (status = 404, body = ErrorBody)))]
pub async fn by_host(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<HostQuery>,
) -> Result<Json<PublicOrganisation>, ApiError> {
    let n = s.native.as_ref();
    let o = org::resolve_host(&s.pool, &q.host, n.org.base_domain.as_deref())
        .await?
        .ok_or(ApiError::NotFound("organisation"))?;
    Ok(Json(PublicOrganisation {
        name: o.name,
        slug: o.slug,
        has_logo: o.has_logo,
    }))
}

/// The organisation's logo, for its sign-in page. Public (an organisation that uploads a logo shows it there).
#[utoipa::path(get, path = "/organisations/{slug}/logo", operation_id = "organisation_logo", params(("slug" = String, Path, description = "Organisation address")), responses(
    (status = 200, content_type = "image/png"), (status = 404, body = ErrorBody)))]
pub async fn logo(
    State(s): State<AppState>,
    ApiPath(slug): ApiPath<String>,
) -> Result<impl IntoResponse, ApiError> {
    let (kind, bytes) = org::public_logo(&s.pool, &slug)
        .await?
        .ok_or(ApiError::NotFound("logo"))?;
    // A logo may be an SVG: the sandbox policy stops any script in it running if the address is opened directly.
    Ok((
        [
            (header::CONTENT_TYPE, kind),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox".into(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CACHE_CONTROL, "public, max-age=300".into()),
        ],
        bytes,
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct JoinBody {
    pub display_name: String,
    pub email: String,
    /// 10-128 characters, not containing the email or name. Kept hashed until an administrator approves.
    pub password: String,
    /// Bots fill this in; people never see it. Must be empty.
    pub website: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct JoinAnswer {
    /// `pending` (an administrator has to approve) or `member` (you can sign in now).
    pub status: String,
}

/// Asks to join the organisation, with an email address from one of its allowed domains. Public, rate limited. 422 with one
/// message for every refusal (policy off, other domain, unknown organisation), so it reveals nothing about either.
#[utoipa::path(post, path = "/organisations/{slug}/join-requests", operation_id = "request_to_join", request_body = JoinBody,
    params(("slug" = String, Path, description = "Organisation address")), responses(
    (status = 202, body = JoinAnswer), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody),
    (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn join(
    State(s): State<AppState>,
    client: Client,
    ApiPath(slug): ApiPath<String>,
    ApiJson(b): ApiJson<JoinBody>,
) -> Result<(StatusCode, Json<JoinAnswer>), ApiError> {
    let n = s.native.as_ref();
    if b.website.as_deref().is_some_and(|w| !w.trim().is_empty()) {
        return Err(ApiError::Validation("could not send the request".into()));
    }
    let r = native::request_join(
        &s.pool,
        n.signer.issuer(),
        &slug,
        &b.display_name,
        &b.email,
        &b.password,
        OrgConfig::AUTO_JOIN_AVAILABLE,
        &client.ctx(),
    )
    .await
    .map_err(map)?;
    let status = if r == Joined::Member {
        "member"
    } else {
        "pending"
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(JoinAnswer {
            status: status.into(),
        }),
    ))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DomainQuery {
    pub domain: String,
}

/// For Caddy's on-demand TLS `ask`: 200 when a certificate may be obtained for `domain` (the main address, `<known slug>.<base>`
/// or a verified custom domain), else 404. Public and carries no body.
#[utoipa::path(get, path = "/domains/allowed", operation_id = "domain_allowed", params(DomainQuery), responses(
    (status = 200, description = "Allowed"), (status = 404, body = ErrorBody)))]
pub async fn allowed(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<DomainQuery>,
) -> Result<StatusCode, ApiError> {
    let n = s.native.as_ref();
    if org::host_allowed(
        &s.pool,
        &q.domain,
        n.org.base_domain.as_deref(),
        n.org.main_host.as_deref(),
    )
    .await?
    {
        Ok(StatusCode::OK)
    } else {
        Err(ApiError::NotFound("domain"))
    }
}

// ---- Administration > Organisation ----

#[derive(Serialize, ToSchema)]
pub struct OrganisationView {
    #[serde(flatten)]
    pub settings: OrgSettings,
    pub base_domain: Option<String>,
    /// `<slug>.<base domain>`, when both exist.
    pub address: Option<String>,
    pub domains: Vec<DomainView>,
    /// Whether joining without approval can be chosen (needs email verification, which does not exist yet).
    pub auto_join_available: bool,
}

async fn view(
    s: &AppState,
    n: &NativeState,
    user: &AuthUser,
) -> Result<OrganisationView, ApiError> {
    let mut tx = s.tenant_tx(user).await?;
    let settings = settings::get(&mut tx).await?;
    let domains = settings::list_domains(&mut tx).await?;
    let address = settings
        .slug
        .as_ref()
        .zip(n.org.base_domain.as_ref())
        .map(|(s, b)| format!("{s}.{b}"));
    Ok(OrganisationView {
        settings,
        base_domain: n.org.base_domain.clone(),
        address,
        domains,
        auto_join_available: OrgConfig::AUTO_JOIN_AVAILABLE,
    })
}

/// The organisation's name, address, custom domains and joining rules. Needs `organisation.manage`.
#[utoipa::path(get, path = "/organisation", operation_id = "get_organisation", security(("bearer" = [])), responses(
    (status = 200, body = OrganisationView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<OrganisationView>, ApiError> {
    let n = s.native.as_ref();
    user.require("organisation.manage", Scope::Tenant)?;
    Ok(Json(view(&s, n, &user).await?))
}

/// Changes the name, address or joining rules. Changing the address makes the old one stop working at once, with no redirect.
/// Needs `organisation.manage`; 409 when the address is taken.
#[utoipa::path(patch, path = "/organisation", operation_id = "update_organisation", security(("bearer" = [])), request_body = SettingsPatch, responses(
    (status = 200, body = OrganisationView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(b): ApiJson<SettingsPatch>,
) -> Result<Json<OrganisationView>, ApiError> {
    let n = s.native.as_ref();
    user.authorize(
        &s,
        &rid.0,
        "organisation.manage",
        Scope::Tenant,
        "organisation.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    settings::update(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        b,
        OrgConfig::AUTO_JOIN_AVAILABLE,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(view(&s, n, &user).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct DomainInput {
    /// For example `erp.acme.com`.
    pub domain: String,
}

/// Claims a custom domain and returns the DNS TXT record to publish. Needs `organisation.manage`.
#[utoipa::path(post, path = "/organisation/domains", operation_id = "add_domain", security(("bearer" = [])), request_body = DomainInput, responses(
    (status = 201, body = DomainView), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn add_domain(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(b): ApiJson<DomainInput>,
) -> Result<(StatusCode, Json<DomainView>), ApiError> {
    let n = s.native.as_ref();
    user.authorize(
        &s,
        &rid.0,
        "organisation.manage",
        Scope::Tenant,
        "domain.add",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let d = settings::add_domain(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        &b.domain,
        n.org.base_domain.as_deref(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(d)))
}

/// Checks the DNS TXT record and, when it is there, marks the domain verified. 422 with what was (not) found; 409 when another
/// organisation verified the domain first. Needs `organisation.manage`.
#[utoipa::path(post, path = "/organisation/domains/{id}/verify", operation_id = "verify_domain", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Domain id")), responses(
    (status = 200, body = DomainView), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn verify_domain(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<DomainView>, ApiError> {
    let n = s.native.as_ref();
    user.authorize(
        &s,
        &rid.0,
        "organisation.manage",
        Scope::Tenant,
        "domain.verify",
    )
    .await?;
    // Read first and release the connection: the lookup is network I/O and must not hold a transaction open.
    let mut read = s.tenant_tx(&user).await?;
    let (domain, token, done) = settings::domain_to_verify(&mut read, id).await?;
    drop(read);
    if !done {
        let found = org::dns_txt_has(&n.org.doh_url, &domain, &token)
            .await
            .map_err(ApiError::Unavailable)?;
        if !found {
            return Err(ApiError::Validation(format!("no TXT record _atlas-verify.{domain} with that value was found yet; DNS changes can take a while to spread")));
        }
    }
    let mut tx = s.tenant_tx(&user).await?;
    let d = settings::mark_domain_verified(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        "dns",
    )
    .await?;
    tx.commit().await?;
    Ok(Json(d))
}

/// Removes a custom domain. Needs `organisation.manage`.
#[utoipa::path(delete, path = "/organisation/domains/{id}", operation_id = "remove_domain", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Domain id")), responses(
    (status = 204, description = "Removed"), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn remove_domain(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "organisation.manage",
        Scope::Tenant,
        "domain.remove",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    settings::remove_domain(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct DeleteOrganisationBody {
    /// The organisation's exact name, typed by the person (ADR 0046).
    pub confirm: String,
}

/// Deletes the organisation (a soft delete, ADR 0046): nobody can sign in any more, partner links and sessions end, ledgers and the
/// audit log are kept. Needs `organisation.manage` and the exact name in `confirm` (422 otherwise).
#[utoipa::path(delete, path = "/organisation", operation_id = "delete_organisation", security(("bearer" = [])), request_body = DeleteOrganisationBody, responses(
    (status = 204, description = "Deleted"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn delete_organisation(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(b): ApiJson<DeleteOrganisationBody>,
) -> Result<StatusCode, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "organisation.manage",
        Scope::Tenant,
        "organisation.delete",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    settings::delete(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        &b.confirm,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// People waiting to join. Needs `user.write`.
#[utoipa::path(get, path = "/join-requests", operation_id = "list_join_requests", security(("bearer" = [])), responses(
    (status = 200, body = Vec<JoinRequest>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_requests(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<JoinRequest>>, ApiError> {
    user.require("user.write", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(settings::list_requests(&mut tx).await?))
}

/// Approves a request: the person becomes a user with the organisation's default role and can sign in with the password they
/// chose. Needs `user.write`; 409 when the email has an account or no default role is set.
#[utoipa::path(post, path = "/join-requests/{id}/approve", operation_id = "approve_join_request", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")), responses(
    (status = 204, description = "Approved"), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn approve(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let n = s.native.as_ref();
    user.authorize(
        &s,
        &rid.0,
        "user.write",
        Scope::Tenant,
        "join_request.approve",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    settings::approve_request(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        n.signer.issuer(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Declines a request. Needs `user.write`.
#[utoipa::path(post, path = "/join-requests/{id}/reject", operation_id = "reject_join_request", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Request id")), responses(
    (status = 204, description = "Rejected"), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn reject(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "user.write",
        Scope::Tenant,
        "join_request.reject",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    settings::reject_request(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invitation_codes_compare_exactly() {
        assert!(same("s3cret", "s3cret"));
        assert!(!same("s3cret", "s3cre7"));
        assert!(!same("s3cret", "s3cret "));
        assert!(!same("", "x"));
    }
}
