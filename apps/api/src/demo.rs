//! Demo mode (ADR 0042): `ATLAS_DEMO=1` lets strangers try Atlas without any set-up. Organisations made through sign-up
//! expire, and "Try with demo data" signs a visitor in to the one shared demo organisation as a throw-away user. The rules live
//! in `atlas_identity::native` (`demo.rs` there); this is the settings, the one public endpoint and the `atlas-api demo` command.
use crate::auth::AppState;
use crate::extract::ApiJson;
use crate::native_auth::{map_in, respond, Client};
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_identity::native::{self, DemoOrg, TryDemo};
use axum::{extract::State, response::IntoResponse};
use serde::Deserialize;
use utoipa::ToSchema;

/// Demo settings, read from the environment once. Off unless `ATLAS_DEMO` is `1`, `true`, `yes` or `on`.
pub struct DemoConfig {
    pub on: bool,
    /// `ATLAS_DEMO_DAYS` (7): organisations and visitor accounts last this long.
    pub days: i64,
    /// `ATLAS_DEMO_MAX_ORGS` (200): organisations made through sign-up that have not expired.
    pub max_orgs: i64,
    /// `ATLAS_DEMO_MAX_USERS` (500): visitor accounts that have not expired.
    pub max_users: i64,
    /// `ATLAS_DEMO_MAX_USERS_PER_ORG` (25): people one demo organisation may have.
    pub max_users_per_org: i32,
    /// `ATLAS_DEMO_ORG_SLUG` (`atlas-demo`): the shared organisation's address.
    pub org_slug: String,
    /// `ATLAS_DEMO_MAX_STARTS_PER_HOUR` (300): "Try with demo data" starts per hour across all addresses.
    pub max_starts_per_hour: i64,
    /// `ATLAS_DEMO_MAX_SIGNUPS_PER_HOUR` (60): demo organisations made per hour across all addresses.
    pub max_signups_per_hour: i64,
}

impl DemoConfig {
    pub fn from_env() -> Self {
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|v| v.trim().to_lowercase())
                .filter(|v| !v.is_empty())
        };
        // A number below 1 would make every limit refuse everyone, so it falls back to the default.
        let num = |k: &str, default: i64| {
            get(k)
                .and_then(|v| v.parse::<i64>().ok())
                .filter(|v| *v >= 1)
                .unwrap_or(default)
        };
        Self {
            on: matches!(
                get("ATLAS_DEMO").as_deref(),
                Some("1" | "true" | "yes" | "on")
            ),
            days: num("ATLAS_DEMO_DAYS", 7).min(365),
            max_orgs: num("ATLAS_DEMO_MAX_ORGS", 200),
            max_users: num("ATLAS_DEMO_MAX_USERS", 500),
            max_users_per_org: num("ATLAS_DEMO_MAX_USERS_PER_ORG", 25).min(10_000) as i32,
            org_slug: atlas_identity::native::shared_slug_from_env(),
            max_starts_per_hour: num("ATLAS_DEMO_MAX_STARTS_PER_HOUR", 300),
            max_signups_per_hour: num("ATLAS_DEMO_MAX_SIGNUPS_PER_HOUR", 60),
        }
    }

    /// What a new sign-up organisation is held to, or None when demo mode is off.
    pub fn org_limits(&self) -> Option<DemoOrg> {
        self.on.then_some(DemoOrg {
            days: self.days,
            max_orgs: self.max_orgs,
            max_users: self.max_users_per_org,
            max_per_hour: self.max_signups_per_hour,
        })
    }
}

#[derive(Deserialize, ToSchema)]
pub struct TryBody {
    /// Bots fill this in; people never see it. Must be empty.
    pub website: Option<String>,
}

/// Signs a visitor in to the shared demo organisation as a new throw-away user (the session is returned like `/auth/login`).
/// The user can create documents but cannot administer people, roles or settings, and stops working after `ATLAS_DEMO_DAYS`.
/// 404 when demo mode is off; 503 when the demo organisation has not been set up or the visitor limit is reached; 429 when
/// this address has started too many.
#[utoipa::path(post, path = "/demo/try", operation_id = "demo_try", request_body = TryBody, responses(
    (status = 200, body = crate::native_auth::Session), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody),
    (status = 429, body = ErrorBody), (status = 503, body = ErrorBody)))]
pub async fn try_demo(
    State(s): State<AppState>,
    client: Client,
    ApiJson(b): ApiJson<TryBody>,
) -> Result<impl IntoResponse, ApiError> {
    let n = s.native.as_ref();
    let d = &n.org.demo;
    if !d.on {
        return Err(ApiError::NotFound("demo"));
    }
    if b.website.as_deref().is_some_and(|w| !w.trim().is_empty()) {
        return Err(ApiError::Validation("could not start the demo".into()));
    }
    let issued = native::try_demo(
        &s.pool,
        &n.signer,
        TryDemo {
            org_slug: &d.org_slug,
            days: d.days,
            max_users: d.max_users,
            max_per_hour: d.max_starts_per_hour,
        },
        &client.ctx(),
    )
    .await
    .map_err(|e| map_in(e, 3600))? // the demo start limit counts the last hour
    ;
    Ok(respond(n, issued))
}

const USAGE: &str = "usage: atlas-api demo replace <from> | drop [<address>] | adopt <from> | keep <address>   [--force]
  replace <from>  make the organisation just seeded at <from> the shared demo organisation, dropping the current one, in ONE
                  transaction (what scripts/demo-reset.sh runs): a failure leaves the old demo as it was
  drop [address]  remove the shared demo organisation (or another organisation that expires) with all its data
  adopt <from>    like replace, when there is no shared organisation yet
  keep <address>  stop an organisation from expiring: run it for YOUR organisation if it was made while demo mode was on
  --force         allow drop/adopt/replace on an organisation that does not expire
The shared address is ATLAS_DEMO_ORG_SLUG (default atlas-demo).";

/// `atlas-api demo ...`: needs only `DATABASE_URL` and a superuser role (the owner role, like `migrate`).
pub async fn run(url: &str, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let pool = crate::open_database(url).await?;
    let shared = DemoConfig::from_env().org_slug;
    let force = args.iter().any(|a| a == "--force");
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--force")
        .collect();
    match words.as_slice() {
        ["drop", rest @ ..] if rest.len() <= 1 => {
            let slug = rest.first().copied().unwrap_or(&shared);
            let gone = native::drop_by_slug(&pool, slug, &shared, force).await?;
            println!(
                "{}",
                if gone {
                    format!("dropped the organisation {slug}")
                } else {
                    format!("there is no organisation {slug}: nothing to drop")
                }
            );
        }
        ["adopt", from] => {
            native::adopt_shared(&pool, from, &shared, force).await?;
            println!("{from} is now the shared demo organisation at {shared}");
            warn_without_permanent(&pool, &shared).await;
        }
        ["replace", from] => {
            native::replace_shared(&pool, from, &shared, force).await?;
            println!("{from} replaced the shared demo organisation at {shared}");
            warn_without_permanent(&pool, &shared).await;
        }
        ["keep", slug] => {
            let n = sqlx::query(
                "UPDATE tenants SET expires_at = NULL, max_users = NULL WHERE slug = $1",
            )
            .bind(slug)
            .execute(&pool)
            .await?
            .rows_affected();
            if n == 0 {
                return Err(format!("no organisation with the address {slug}").into());
            }
            println!("{slug} no longer expires");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

/// Demo mode gives nobody a permanent organisation by sign-up, and the sweep will not drop anything while none exists.
async fn warn_without_permanent(pool: &sqlx::PgPool, shared: &str) {
    if let Ok(false) = native::has_permanent_organisation(pool, shared).await {
        eprintln!("WARNING: no permanent organisation exists besides the demo one. Create yours and run `atlas-api demo keep <address>` for it; until then expired demo organisations are not dropped.");
    }
}

/// At start-up in demo mode: say loudly when no organisation is permanent (the operator's own), because the sweep then refuses to drop.
pub async fn check_permanent(pool: &sqlx::PgPool, d: &DemoConfig) {
    if d.on
        && matches!(
            native::has_permanent_organisation(pool, &d.org_slug).await,
            Ok(false)
        )
    {
        tracing::warn!("demo mode is on but no permanent organisation exists: create yours, then run `atlas-api demo keep <address>`; expired demo organisations are not dropped until then (docs/deploy/organisations.md)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::NativeState;
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
        routing::{get, post},
        Router,
    };
    use sqlx::PgPool;
    use std::sync::Arc;
    use tower::ServiceExt;

    fn app(pool: PgPool, demo_on: bool) -> Router {
        let signer = atlas_identity::native::Signer::from_pem(
            include_bytes!("../../../crates/platform/identity/tests/fixtures/test_key.pem"),
            "http://atlas.test",
        )
        .unwrap();
        let mut org = crate::signup::OrgConfig::from_env("http://atlas.test");
        org.demo = DemoConfig {
            on: demo_on,
            days: 3,
            max_orgs: 10,
            max_users: 10,
            max_users_per_org: 5,
            org_slug: "atlas-demo".into(),
            max_starts_per_hour: 300,
            max_signups_per_hour: 60,
        };
        org.mode = crate::signup::SignupMode::Open;
        let state = AppState {
            pool,
            verifier: Arc::new(signer.verifier()),
            issuer: Arc::from(signer.issuer()),
            native: Arc::new(NativeState {
                signer,
                mailer: Arc::new(atlas_identity::native::OutboxMailer),
                public_url: "http://atlas.test".into(),
                secure_cookie: false,
                cookie_path: "/api/auth".into(),
                trusted_proxies: 0,
                org,
            }),
        };
        Router::new()
            .route("/demo/try", post(try_demo))
            .route("/signup", post(crate::signup::signup))
            .route("/signup/config", get(crate::signup::config))
            .route("/me", get(crate::system::me))
            .with_state(state)
    }

    async fn send(app: Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
        send_as(app, method, uri, body, "").await
    }

    async fn send_as(
        app: Router,
        method: &str,
        uri: &str,
        body: &str,
        token: &str,
    ) -> (StatusCode, String) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn signup_body(slug: &str) -> String {
        format!(
            r#"{{"organisation":"Org {slug}","slug":"{slug}","admin_name":"Ada Admin","email":"ada@{slug}.test","password":"correct horse battery"}}"#
        )
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn off_means_no_endpoint_no_config_and_no_expiry(pool: PgPool) {
        let (st, _) = send(app(pool.clone(), false), "POST", "/demo/try", "{}").await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        let (_, cfg) = send(app(pool.clone(), false), "GET", "/signup/config", "").await;
        assert!(cfg.contains(r#""demo_days":null"#), "{cfg}");
        for slug in ["first", "second"] {
            let (st, _) = send(
                app(pool.clone(), false),
                "POST",
                "/signup",
                &signup_body(slug),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
        }
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tenants WHERE expires_at IS NOT NULL OR max_users IS NOT NULL",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, 0);
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn on_reports_the_days_and_answers_plainly_when_not_seeded(pool: PgPool) {
        let (_, cfg) = send(app(pool.clone(), true), "GET", "/signup/config", "").await;
        assert!(cfg.contains(r#""demo_days":3"#), "{cfg}");
        let (st, body) = send(app(pool.clone(), true), "POST", "/demo/try", "{}").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("demo-reset.sh"), "{body}");
        // The honeypot is refused before anything else happens.
        let (st, _) = send(
            app(pool.clone(), true),
            "POST",
            "/demo/try",
            r#"{"website":"http://spam"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn demo_sign_ups_all_expire_the_first_too_and_the_shared_address_is_reserved(
        pool: PgPool,
    ) {
        // Nobody gets a permanent organisation by sign-up in demo mode, not even the first: the operator uses `demo keep`.
        for slug in ["mine", "visitor"] {
            let (st, _) = send(
                app(pool.clone(), true),
                "POST",
                "/signup",
                &signup_body(slug),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
        }
        let rows: Vec<(String, bool, Option<i32>)> = sqlx::query_as(
            "SELECT slug, COALESCE(expires_at > now() + interval '2 days 23 hours' AND expires_at < now() + interval '3 days 1 hour', false), max_users FROM tenants ORDER BY created_at",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            [
                ("mine".to_string(), true, Some(5)),
                ("visitor".to_string(), true, Some(5))
            ]
        );
        let (st, body) = send(
            app(pool.clone(), true),
            "POST",
            "/signup",
            &signup_body("atlas-demo"),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }

    /// The banner says what is true of the caller's own organisation: nothing for a permanent one, a date for one that expires,
    /// "shared" for the demo organisation.
    #[sqlx::test(migrations = "../../database/migrations")]
    async fn me_tells_the_banner_what_is_true_of_this_organisation(pool: PgPool) {
        let mut tokens = Vec::new();
        for slug in ["mine", "visitor", "other"] {
            let (st, body) = send(
                app(pool.clone(), true),
                "POST",
                "/signup",
                &signup_body(slug),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            tokens.push(v["access_token"].as_str().unwrap().to_owned());
        }
        sqlx::query("UPDATE tenants SET expires_at = NULL WHERE slug = 'mine'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE tenants SET slug = 'atlas-demo', expires_at = NULL WHERE slug = 'other'",
        )
        .execute(&pool)
        .await
        .unwrap();
        let demo_of = |app: Router, token: String| async move {
            let (st, body) = send_as(app, "GET", "/me", "", &token).await;
            assert_eq!(st, StatusCode::OK, "{body}");
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["demo"].clone()
        };
        assert!(demo_of(app(pool.clone(), true), tokens[0].clone())
            .await
            .is_null());
        // The dev seed's organisation has no slug at all: /me must still answer.
        sqlx::query("UPDATE tenants SET slug = NULL WHERE slug = 'mine'")
            .execute(&pool)
            .await
            .unwrap();
        assert!(demo_of(app(pool.clone(), true), tokens[0].clone())
            .await
            .is_null());
        let expiring = demo_of(app(pool.clone(), true), tokens[1].clone()).await;
        assert_eq!(expiring["kind"], "expiring");
        assert!(expiring["expires_at"].as_str().is_some());
        let shared = demo_of(app(pool.clone(), true), tokens[2].clone()).await;
        assert_eq!(shared["kind"], "shared");
        // With demo mode off nothing is claimed, whatever the organisation.
        assert!(demo_of(app(pool.clone(), false), tokens[1].clone())
            .await
            .is_null());
    }
}
