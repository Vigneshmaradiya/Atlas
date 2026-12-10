use atlas_audit::{record, Actor, Entry};
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

/// The stored row (no secrets: the key is only an environment variable name).
#[derive(sqlx::FromRow)]
pub struct Row {
    pub enabled: bool,
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    pub monthly_request_cap: i32,
    pub allow_private_endpoint: bool,
    pub max_tokens: i32,
    pub user_hourly_limit: i32,
}

macro_rules! cols {
    () => {
        "enabled, provider, base_url, model, api_key_env, monthly_request_cap, allow_private_endpoint, max_tokens, user_hourly_limit"
    };
}

/// What the API returns. The key itself is never returned; `api_key_set` says whether the server can read it.
#[derive(Debug, Serialize, ToSchema)]
pub struct Settings {
    pub enabled: bool,
    /// `anthropic` (Messages API; endpoint defaults to api.anthropic.com), `openai_compatible` or `local` (an OpenAI-compatible server you run).
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    /// Name of the server environment variable holding the key; must start with `ATLAS_AI_KEY_`.
    pub api_key_env: Option<String>,
    pub api_key_set: bool,
    pub monthly_request_cap: i32,
    /// Allows a private-network or plain-http endpoint, for a local model.
    pub allow_private_endpoint: bool,
    pub max_tokens: i32,
    pub user_hourly_limit: i32,
    pub used_this_month: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SettingsInput {
    pub enabled: bool,
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    pub monthly_request_cap: i32,
    pub allow_private_endpoint: bool,
    /// Output token budget per model call, 64 to 8192.
    pub max_tokens: i32,
    /// Requests one user may make per hour, 1 to 10000.
    pub user_hourly_limit: i32,
}

pub(crate) async fn lock(c: &mut PgConnection) -> Result<Option<Row>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ", cols!(), " FROM ai_settings WHERE tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid FOR UPDATE"
    ))
    .fetch_optional(c)
    .await
}

pub(crate) async fn used_this_month(c: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE actor_kind = 'ai' AND action = 'ai.request' AND created_at >= date_trunc('month', now())")
        .fetch_one(c)
        .await
}

pub(crate) async fn used_by_user_last_hour(
    c: &mut PgConnection,
    user: uuid::Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE actor_kind = 'ai' AND action = 'ai.request' AND actor_user_id = $1 AND created_at >= now() - interval '1 hour'")
        .bind(user)
        .fetch_one(c)
        .await
}

pub fn key_is_set(env: &Option<String>) -> bool {
    env.as_deref()
        .is_some_and(|n| std::env::var(n).is_ok_and(|v| !v.is_empty()))
}

pub async fn get_settings(c: &mut PgConnection) -> Result<Settings, ApiError> {
    let row: Option<Row> = sqlx::query_as(concat!("SELECT ", cols!(), " FROM ai_settings"))
        .fetch_optional(&mut *c)
        .await?;
    let used = used_this_month(c).await?;
    let r = row.unwrap_or(Row {
        enabled: false,
        provider: "openai_compatible".into(),
        base_url: None,
        model: None,
        api_key_env: None,
        monthly_request_cap: 1000,
        allow_private_endpoint: false,
        max_tokens: 1024,
        user_hourly_limit: 30,
    });
    Ok(Settings {
        api_key_set: key_is_set(&r.api_key_env),
        enabled: r.enabled,
        provider: r.provider,
        base_url: r.base_url,
        model: r.model,
        api_key_env: r.api_key_env,
        monthly_request_cap: r.monthly_request_cap,
        allow_private_endpoint: r.allow_private_endpoint,
        max_tokens: r.max_tokens,
        user_hourly_limit: r.user_hourly_limit,
        used_this_month: used,
    })
}

fn clean(s: &Option<String>) -> Option<String> {
    s.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Checks an endpoint address: https unless a private endpoint is explicitly allowed, no credentials in the URL.
/// The address is checked again (DNS) at connection time.
pub fn check_base_url(url: &str, allow_private: bool) -> Result<(), ApiError> {
    let u = reqwest::Url::parse(url).map_err(|_| bad("endpoint is not a valid address"))?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(bad("endpoint must not carry credentials"));
    }
    match u.scheme() {
        "https" => {}
        "http" if allow_private => {}
        _ => {
            return Err(bad(
                "endpoint must start with https:// (http:// needs the private-endpoint option)",
            ))
        }
    }
    if u.host_str().is_none() {
        return Err(bad("endpoint needs a host"));
    }
    Ok(())
}

/// Replaces the settings. Needs the caller to hold `ai.settings` (checked by the HTTP layer). Audited as a human action.
pub async fn put_settings(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: SettingsInput,
) -> Result<Settings, ApiError> {
    if !["anthropic", "openai_compatible", "local"].contains(&i.provider.as_str()) {
        return Err(bad(
            "provider must be anthropic, openai_compatible or local",
        ));
    }
    if !(1..=1_000_000).contains(&i.monthly_request_cap) {
        return Err(bad("monthly request cap must be 1 to 1000000"));
    }
    if !(64..=8192).contains(&i.max_tokens) {
        return Err(bad("max tokens must be 64 to 8192"));
    }
    if !(1..=10_000).contains(&i.user_hourly_limit) {
        return Err(bad("per-user hourly limit must be 1 to 10000"));
    }
    let (url, model, env) = (clean(&i.base_url), clean(&i.model), clean(&i.api_key_env));
    if let Some(u) = &url {
        check_base_url(u, i.allow_private_endpoint)?;
    }
    if model.as_deref().is_some_and(|m| m.chars().count() > 100) {
        return Err(bad("model is at most 100 characters"));
    }
    if let Some(e) = &env {
        let ok = e.len() <= 54
            && e.strip_prefix("ATLAS_AI_KEY_").is_some_and(|r| {
                !r.is_empty()
                    && r.chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            });
        if !ok {
            return Err(bad(
                "key variable must look like ATLAS_AI_KEY_NAME (capitals, digits, underscore)",
            ));
        }
    }
    // The anthropic provider defaults its endpoint to https://api.anthropic.com.
    if i.enabled && (model.is_none() || (url.is_none() && i.provider != "anthropic")) {
        return Err(bad("endpoint and model are required to switch AI on"));
    }
    sqlx::query(
        "INSERT INTO ai_settings (tenant_id, enabled, provider, base_url, model, api_key_env, monthly_request_cap, allow_private_endpoint, max_tokens, user_hourly_limit, updated_by, updated_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())
         ON CONFLICT (tenant_id) DO UPDATE SET enabled = $1, provider = $2, base_url = $3, model = $4, api_key_env = $5,
           monthly_request_cap = $6, allow_private_endpoint = $7, max_tokens = $8, user_hourly_limit = $9, updated_by = $10, updated_at = now()",
    )
    .bind(i.enabled)
    .bind(&i.provider)
    .bind(&url)
    .bind(&model)
    .bind(&env)
    .bind(i.monthly_request_cap)
    .bind(i.allow_private_endpoint)
    .bind(i.max_tokens)
    .bind(i.user_hourly_limit)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action: "ai.settings_updated",
            entity_type: "ai_settings",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "enabled": i.enabled, "provider": i.provider, "model": model, "base_url": url, "cap": i.monthly_request_cap }),
        },
    )
    .await?;
    get_settings(c).await
}
