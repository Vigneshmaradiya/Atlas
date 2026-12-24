use crate::auth::{AppState, AuthUser};
use atlas_errors::ApiError;
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::Serialize;
use std::{sync::Arc, time::Duration};
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct Me {
    pub user_id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub tenant_name: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    /// The caller's display language code ("en"; the only one today).
    pub language: String,
    /// True when the caller has stored a signature image.
    pub has_signature: bool,
    /// The caller's role names, sorted.
    pub roles: Vec<String>,
    /// What this user may do, sorted. For showing or hiding controls only: the API enforces every permission itself.
    pub permissions: Vec<String>,
    /// Ids of the business modules this organisation has on. For showing or hiding screens only.
    pub modules: Vec<String>,
    /// Present only in demo mode, and only for an organisation that is a demo (ADR 0042): the shared demo organisation or one that
    /// expires. The operator's own organisation has none, so the banner never claims data will be deleted that will not be.
    pub demo: Option<MeDemo>,
}

#[derive(Serialize, ToSchema)]
pub struct MeDemo {
    /// `shared` (visitors share it; it is reset every night) or `expiring` (deleted at `expires_at`).
    pub kind: String,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// The authenticated caller, their tenant and their permissions.
#[utoipa::path(get, path = "/me", security(("bearer" = [])), responses(
    (status = 200, body = Me), (status = 401, body = ErrorBody)))]
pub async fn me(State(s): State<AppState>, user: AuthUser) -> Result<Json<Me>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    // `slug` is nullable: an organisation made before slugs existed, or by the dev seed, has none.
    let (tenant_name, slug, expires_at): (
        String,
        Option<String>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as("SELECT name, slug, expires_at FROM tenants WHERE id = $1")
        .bind(user.tenant_id)
        .fetch_one(&mut *tx)
        .await?;
    let d = &s.native.org.demo;
    let demo = if !d.on {
        None
    } else if slug.as_deref() == Some(d.org_slug.as_str()) {
        Some(MeDemo {
            kind: "shared".into(),
            expires_at: None,
        })
    } else {
        expires_at.map(|at| MeDemo {
            kind: "expiring".into(),
            expires_at: Some(at),
        })
    };
    let me = atlas_administration::get_user(&mut tx, user.user_id).await?;
    let modules = atlas_administration::list_modules(&mut tx)
        .await?
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| m.id)
        .collect();
    let mut permissions: Vec<String> = user.permissions.iter().cloned().collect();
    permissions.sort();
    Ok(Json(Me {
        user_id: user.user_id,
        tenant_id: user.tenant_id,
        tenant_name,
        email: me.email,
        display_name: me.display_name,
        language: atlas_administration::user_language(&mut tx, user.user_id).await?,
        has_signature: atlas_administration::signature::get(&mut tx, user.user_id)
            .await?
            .is_some(),
        roles: me.roles,
        permissions,
        modules,
        demo,
    }))
}

#[derive(serde::Deserialize, ToSchema)]
pub struct ProfileInput {
    pub display_name: String,
    pub language: String,
}

/// Changes the caller's own display name and language. Any signed-in user may; it touches only their own row.
#[utoipa::path(patch, path = "/me", operation_id = "update_profile", security(("bearer" = [])), request_body = ProfileInput, responses(
    (status = 200, body = atlas_administration::UserRow), (status = 401, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_profile(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<crate::auth::RequestId>,
    crate::extract::ApiJson(b): crate::extract::ApiJson<ProfileInput>,
) -> Result<Json<atlas_administration::UserRow>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = atlas_audit::Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out =
        atlas_administration::update_profile(&mut tx, &actor, &b.display_name, &b.language).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Error body shared by every non-2xx response (see `atlas_errors::ApiError`).
#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    /// Machine-readable: validation_failed, unauthorized, forbidden, not_found, conflict, rate_limited, payload_too_large, unavailable, internal.
    code: String,
    message: String,
    /// The same id as the `x-request-id` response header: quote it when asking for help, it finds the server's log lines.
    request_id: Option<String>,
    /// A 422 about one input: its key in the request body.
    field: Option<String>,
    /// A 403: the permission the caller lacks.
    permission: Option<String>,
}

/// 200 only while the database answers; otherwise 503.
#[utoipa::path(get, path = "/health", responses((status = 200, description = "Database reachable"), (status = 503, description = "Database unreachable")))]
pub async fn health(State(state): State<AppState>) -> StatusCode {
    let pool = state.pool;
    // The timeout covers a dead idle connection, which the pool's acquire timeout does not.
    let check = tokio::time::timeout(
        Duration::from_secs(3),
        sqlx::query("SELECT 1").execute(&pool),
    );
    match check.await {
        Ok(Ok(_)) => StatusCode::OK,
        _ => {
            tracing::error!("health check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

/// 200 while the process answers. Does not touch the database: an orchestrator restarts the process only when this fails.
#[utoipa::path(get, path = "/livez", responses((status = 200, description = "The process is up")))]
pub async fn livez() -> StatusCode {
    StatusCode::OK
}

#[derive(Serialize, ToSchema)]
pub struct Version {
    /// The release number (workspace version in Cargo.toml).
    version: &'static str,
    /// The commit this build came from, when `ATLAS_GIT_SHA` was set at build time.
    git_sha: Option<&'static str>,
    /// Highest migration applied to the database (null if it cannot be read).
    schema_version: Option<i64>,
    /// The oldest schema this build can upgrade from (database/migrations/.baseline).
    min_schema_supported: i64,
}

/// What is running: release, build and database schema. Public; nothing in it is tenant data.
#[utoipa::path(get, path = "/version", responses((status = 200, body = Version)))]
pub async fn version(State(state): State<AppState>) -> Json<Version> {
    let schema = tokio::time::timeout(
        Duration::from_secs(3),
        sqlx::query_scalar::<_, Option<i64>>(
            "SELECT max(version) FROM _sqlx_migrations WHERE success",
        )
        .fetch_one(&state.pool),
    )
    .await;
    Json(Version {
        version: env!("CARGO_PKG_VERSION"),
        git_sha: option_env!("ATLAS_GIT_SHA").filter(|s| !s.is_empty()),
        schema_version: schema.ok().and_then(Result::ok).flatten(),
        min_schema_supported: atlas_database::min_schema_supported(),
    })
}

/// Keep in step with `MAX_ATTEMPTS` in `apps/worker/src/main.rs`: events past it are "dead", not backlog.
const OUTBOX_MAX_ATTEMPTS: i32 = 5;

/// Outbox backlog: events waiting (not dead), the age in seconds of the oldest, and dead events (retries used up).
async fn outbox_stats(pool: &sqlx::PgPool) -> Result<(i64, i64, i64), sqlx::Error> {
    // The plain pool connects as the table owner, so this sees every tenant's events (RLS does not apply to it).
    sqlx::query_as(
        "SELECT count(*) FILTER (WHERE attempts < $1),
                COALESCE(EXTRACT(EPOCH FROM now() - min(created_at) FILTER (WHERE attempts < $1))::bigint, 0),
                count(*) FILTER (WHERE attempts >= $1)
           FROM outbox_events WHERE published_at IS NULL",
    )
    .bind(OUTBOX_MAX_ATTEMPTS)
    .fetch_one(pool)
    .await
}

#[derive(Serialize)]
struct Ready {
    status: &'static str,
    /// Why it is not ready, in words that carry no addresses or secrets. Absent when ready.
    reason: Option<String>,
    database: bool,
    /// Newest migration applied / newest this build knows. Ready needs applied >= expected.
    migrations: Migrations,
    /// Reported only: a backlog never makes the API unready (that is a worker problem, see the runbook).
    outbox: Outbox,
}

#[derive(Serialize)]
struct Migrations {
    applied: Option<i64>,
    expected: i64,
}

#[derive(Serialize)]
struct Outbox {
    pending: Option<i64>,
    oldest_age_seconds: Option<i64>,
    dead: Option<i64>,
    /// More than 1000 waiting, or the oldest waited over 5 minutes.
    lagging: bool,
}

/// Ready to take traffic: the database answers and its migrations reach this build's newest. 503 otherwise. The body
/// also reports the outbox backlog (never a reason to fail).
#[utoipa::path(get, path = "/readyz", responses((status = 200, description = "Ready"), (status = 503, description = "Not ready")))]
pub async fn readyz(State(state): State<AppState>) -> Response {
    let probe = async {
        let applied: Option<i64> =
            sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
                .fetch_one(&state.pool)
                .await?;
        Ok::<_, sqlx::Error>((applied, outbox_stats(&state.pool).await?))
    };
    let result = tokio::time::timeout(Duration::from_secs(3), probe).await;
    let expected = atlas_database::latest_migration();
    let (applied, stats) = match result {
        Ok(Ok((a, s))) => (a, Some(s)),
        _ => (None, None),
    };
    let database = stats.is_some();
    let ready = database && applied.is_some_and(|a| a >= expected);
    let reason = if !database {
        Some("the database does not answer".to_owned())
    } else if !ready {
        Some(format!(
            "the database schema is behind this build (applied {}, needs {expected}); run `atlas-api migrate`",
            applied.map_or_else(|| "none".to_owned(), |a| a.to_string())
        ))
    } else {
        None
    };
    let body = Ready {
        status: if ready { "ready" } else { "not_ready" },
        reason,
        database,
        migrations: Migrations { applied, expected },
        outbox: Outbox {
            pending: stats.map(|s| s.0),
            oldest_age_seconds: stats.map(|s| s.1),
            dead: stats.map(|s| s.2),
            lagging: stats.is_some_and(|s| s.0 > 1000 || s.1 > 300),
        },
    };
    if !ready {
        tracing::error!(database, ?applied, expected, "readiness check failed");
    }
    (
        if ready {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(body),
    )
        .into_response()
}

/// Prometheus metrics. 404 unless `ATLAS_METRICS_TOKEN` is set; then needs `Authorization: Bearer <token>`.
pub async fn metrics(
    State(state): State<AppState>,
    Extension(settings): Extension<Arc<crate::hardening::Settings>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some(expected) = &settings.metrics_token else {
        return Err(ApiError::NotFound("route"));
    };
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if !crate::hardening::token_matches(given, expected) {
        return Err(ApiError::Unauthorized);
    }
    let pending = outbox_stats(&state.pool).await.map(|s| s.0).unwrap_or(-1);
    let (size, idle) = (state.pool.size(), state.pool.num_idle() as u32);
    let text = crate::hardening::metrics().render(
        idle,
        size.saturating_sub(idle),
        state.pool.options().get_max_connections(),
        pending,
    );
    Ok((
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        text,
    )
        .into_response())
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound("route")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request, routing::get, Router};
    use sqlx::PgPool;
    use tower::ServiceExt;

    fn app(pool: PgPool, token: Option<&str>) -> Router {
        // A throwaway key made only for tests; it signs nothing real.
        let signer = atlas_identity::native::Signer::from_pem(
            include_bytes!("../../../crates/platform/identity/tests/fixtures/test_key.pem"),
            "http://atlas.test",
        )
        .unwrap();
        let state = AppState {
            pool,
            verifier: Arc::new(signer.verifier()),
            issuer: Arc::from(signer.issuer()),
            native: Arc::new(crate::auth::NativeState {
                signer,
                mailer: Arc::new(atlas_identity::native::OutboxMailer),
                public_url: "http://atlas.test".into(),
                secure_cookie: false,
                cookie_path: "/api/auth".into(),
                trusted_proxies: 0,
                org: crate::signup::OrgConfig::from_env("http://atlas.test"),
            }),
        };
        let settings = Arc::new(crate::hardening::Settings {
            request_timeout: None,
            max_body_bytes: 1024,
            hsts: false,
            metrics_token: token.map(str::to_owned),
            rate_per_min: 0,
        });
        Router::new()
            .route("/livez", get(livez))
            .route("/readyz", get(readyz))
            .route("/version", get(version))
            .route("/metrics", get(metrics))
            .layer(Extension(settings))
            .with_state(state)
    }

    async fn call(app: Router, uri: &str, auth: Option<&str>) -> (StatusCode, String) {
        let mut req = Request::get(uri);
        if let Some(a) = auth {
            req = req.header("authorization", a);
        }
        let res = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let status = res.status();
        let body = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn live_and_ready_report_state(pool: PgPool) {
        assert_eq!(
            call(app(pool.clone(), None), "/livez", None).await.0,
            StatusCode::OK
        );
        let (status, body) = call(app(pool.clone(), None), "/readyz", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["status"], "ready");
        assert_eq!(v["migrations"]["applied"], v["migrations"]["expected"]);
        assert_eq!(v["outbox"]["pending"], 0);
        assert_eq!(v["outbox"]["lagging"], false);
        // A migration this build knows but the database lacks makes it unready.
        sqlx::query(
            "DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations)",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            call(app(pool, None), "/readyz", None).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn version_reports_release_and_schema(pool: PgPool) {
        let (status, body) = call(app(pool, None), "/version", None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["schema_version"], atlas_database::latest_migration());
        assert_eq!(
            v["min_schema_supported"],
            atlas_database::min_schema_supported()
        );
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn metrics_need_the_token_and_are_off_without_one(pool: PgPool) {
        assert_eq!(
            call(app(pool.clone(), None), "/metrics", None).await.0,
            StatusCode::NOT_FOUND
        );
        let a = app(pool, Some("s3cret"));
        assert_eq!(
            call(a.clone(), "/metrics", None).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(a.clone(), "/metrics", Some("Bearer nope")).await.0,
            StatusCode::UNAUTHORIZED
        );
        let (status, body) = call(a, "/metrics", Some("Bearer s3cret")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("db_pool_connections{state=\"max\"}")
                && body.contains("outbox_pending 0")
        );
    }
}
