use crate::connect::{check_header_name, check_key, Secret};
use crate::presets::{is_custom, is_provider, preset};
use crate::secret::Vault;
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
    pub tenant_id: uuid::Uuid,
    /// The provider key sealed with the server secret (ADR 0040). Never leaves this crate in clear.
    pub api_key_cipher: Option<String>,
    pub extra_header_name: Option<String>,
    pub enabled: bool,
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    pub monthly_request_cap: i32,
    pub allow_private_endpoint: bool,
    pub max_tokens: i32,
    pub user_hourly_limit: i32,
    pub price_input_per_m: Option<String>,
    pub price_output_per_m: Option<String>,
    pub connection_name: Option<String>,
}

macro_rules! cols {
    () => {
        "tenant_id, api_key_cipher, extra_header_name, enabled, provider, base_url, model, api_key_env, monthly_request_cap, allow_private_endpoint, max_tokens, user_hourly_limit, price_input_per_m::text AS price_input_per_m, price_output_per_m::text AS price_output_per_m, connection_name"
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
    /// Whether a usable key exists (stored or from the environment). The key itself is never returned, not even a hint.
    pub api_key_set: bool,
    /// `stored` (encrypted in the database), `stored_unreadable` (the server secret changed: enter it again), `env` or `none`.
    pub api_key_source: String,
    /// Whether the server has `ATLAS_SECRETS_KEY`, which storing a key needs.
    pub secrets_key_configured: bool,
    /// Custom endpoints: a second header that also carries the key.
    pub extra_header_name: Option<String>,
    pub monthly_request_cap: i32,
    /// Allows a private-network or plain-http endpoint, for a local model.
    pub allow_private_endpoint: bool,
    pub max_tokens: i32,
    pub user_hourly_limit: i32,
    /// What the provider charges per million input tokens, as entered (any currency). Optional; used for cost estimates.
    pub price_input_per_m: Option<String>,
    pub price_output_per_m: Option<String>,
    /// A name for this connection (for example "Production key"), recorded with each call so the usage dashboard can tell keys apart.
    pub connection_name: Option<String>,
    pub used_this_month: i64,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct SettingsInput {
    pub enabled: bool,
    /// `anthropic`, `openai`, `gemini`, `mistral`, `groq`, `openrouter`, `together` (fixed addresses), or `openai_compatible` / `local` (custom endpoint).
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    /// A new key to store, encrypted. Write-only: empty or missing keeps the stored key.
    #[serde(default)]
    pub api_key: Option<Secret>,
    /// Deletes the stored key (ignored when `api_key` is given).
    #[serde(default)]
    pub clear_api_key: bool,
    /// Custom endpoints: a second header that also carries the key.
    #[serde(default)]
    pub extra_header_name: Option<String>,
    pub monthly_request_cap: i32,
    pub allow_private_endpoint: bool,
    /// Output token budget per model call, 64 to 8192.
    pub max_tokens: i32,
    /// Requests one user may make per hour, 1 to 10000.
    pub user_hourly_limit: i32,
    /// Price per million input tokens, a plain decimal such as `2.5`. Optional.
    #[serde(default)]
    pub price_input_per_m: Option<String>,
    #[serde(default)]
    pub price_output_per_m: Option<String>,
    /// Up to 60 characters. Optional.
    #[serde(default)]
    pub connection_name: Option<String>,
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
        tenant_id: uuid::Uuid::nil(),
        api_key_cipher: None,
        extra_header_name: None,
        enabled: false,
        provider: "openai_compatible".into(),
        base_url: None,
        model: None,
        api_key_env: None,
        monthly_request_cap: 1000,
        allow_private_endpoint: false,
        max_tokens: 1024,
        user_hourly_limit: 30,
        price_input_per_m: None,
        price_output_per_m: None,
        connection_name: None,
    });
    let source = if r.api_key_cipher.is_some() {
        if crate::connect::stored_key_opens(&r) {
            "stored"
        } else {
            "stored_unreadable"
        }
    } else if key_is_set(&r.api_key_env) {
        "env"
    } else {
        "none"
    };
    Ok(Settings {
        api_key_set: source == "stored" || source == "env",
        api_key_source: source.into(),
        secrets_key_configured: Vault::from_env().is_ok(),
        extra_header_name: r.extra_header_name,
        enabled: r.enabled,
        provider: r.provider,
        base_url: r.base_url,
        model: r.model,
        api_key_env: r.api_key_env,
        monthly_request_cap: r.monthly_request_cap,
        allow_private_endpoint: r.allow_private_endpoint,
        max_tokens: r.max_tokens,
        user_hourly_limit: r.user_hourly_limit,
        price_input_per_m: r.price_input_per_m,
        price_output_per_m: r.price_output_per_m,
        connection_name: r.connection_name,
        used_this_month: used,
    })
}

/// A plain non-negative decimal price: digits, at most one point, at most 4 decimals. Never parsed as a float.
pub(crate) fn price_text(v: &Option<String>, what: &str) -> Result<Option<String>, ApiError> {
    match clean(v) {
        None => Ok(None),
        Some(t)
            if t.len() <= 12
                && t.chars().filter(|c| *c == '.').count() <= 1
                && t.chars().all(|c| c.is_ascii_digit() || c == '.')
                && !t.starts_with('.')
                && !t.ends_with('.')
                && t.split('.').nth(1).is_none_or(|d| d.len() <= 4) =>
        {
            Ok(Some(t))
        }
        Some(_) => Err(bad(&format!("{what} must be a plain number such as 2.5"))),
    }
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

/// Replaces the settings. Needs the caller to hold `ai.settings` (checked by the HTTP layer). Audited as a human action;
/// the audit row says whether a key was set, removed, kept or dropped, never the key.
pub async fn put_settings(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: SettingsInput,
) -> Result<Settings, ApiError> {
    if !is_provider(&i.provider) {
        return Err(bad("unknown provider"));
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
    let price_in = price_text(&i.price_input_per_m, "the input price")?;
    let price_out = price_text(&i.price_output_per_m, "the output price")?;
    let connection_name = clean(&i.connection_name);
    if connection_name
        .as_deref()
        .is_some_and(|n| n.chars().count() > 60)
    {
        return Err(bad("the connection name must be 60 characters or fewer"));
    }
    let custom = is_custom(&i.provider);
    let fixed = preset(&i.provider).filter(|p| p.id != "anthropic");
    // A preset (other than legacy Anthropic) has one address and never a private one, whatever the form says.
    let url = match fixed {
        Some(p) => Some(p.base_url.to_string()),
        None => clean(&i.base_url),
    };
    let allow_private = i.allow_private_endpoint && fixed.is_none();
    let (model, env) = (clean(&i.model), clean(&i.api_key_env));
    let extra = if custom {
        clean(&i.extra_header_name)
    } else {
        None
    };
    if let Some(n) = &extra {
        check_header_name(n)?;
    }
    if let Some(u) = &url {
        check_base_url(u, allow_private)?;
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
    let tenant: uuid::Uuid =
        sqlx::query_scalar("SELECT NULLIF(current_setting('app.tenant_id', true), '')::uuid")
            .fetch_one(&mut *c)
            .await?;
    let old = lock(c).await?;
    // The stored key. A new one replaces it; "remove" deletes it; otherwise it is kept, but only while the provider,
    // address and header are the same, so it can never be sent to an address typed later without being entered again.
    let typed = i
        .api_key
        .as_ref()
        .map(|k| k.0.trim())
        .filter(|k| !k.is_empty());
    let (cipher, key_action) = match (typed, &old) {
        (Some(k), _) => {
            let k = check_key(k)?;
            let sealed = Vault::from_env()
                .and_then(|v| v.seal(tenant, k))
                .map_err(|e| bad(e.0))?;
            (Some(sealed), "set")
        }
        (None, _) if i.clear_api_key => (None, "removed"),
        (None, Some(o)) if o.api_key_cipher.is_some() => {
            let same = o.provider == i.provider
                && o.base_url.as_deref().map(|u| u.trim_end_matches('/'))
                    == url.as_deref().map(|u| u.trim_end_matches('/'))
                && o.extra_header_name == extra;
            if same {
                (o.api_key_cipher.clone(), "kept")
            } else {
                (None, "dropped")
            }
        }
        _ => (None, "none"),
    };
    if i.enabled {
        // The anthropic provider defaults its endpoint to https://api.anthropic.com.
        if model.is_none() || (url.is_none() && i.provider != "anthropic") {
            return Err(bad("endpoint and model are required to switch AI on"));
        }
        if !custom && cipher.is_none() && !key_is_set(&env) {
            return Err(bad("add the provider's API key before switching AI on"));
        }
    }
    sqlx::query(
        "INSERT INTO ai_settings (tenant_id, enabled, provider, base_url, model, api_key_env, api_key_cipher, extra_header_name, monthly_request_cap, allow_private_endpoint, max_tokens, user_hourly_limit, updated_by, price_input_per_m, price_output_per_m, connection_name, updated_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13::numeric, $14::numeric, $15, now())
         ON CONFLICT (tenant_id) DO UPDATE SET enabled = $1, provider = $2, base_url = $3, model = $4, api_key_env = $5, api_key_cipher = $6, extra_header_name = $7,
           monthly_request_cap = $8, allow_private_endpoint = $9, max_tokens = $10, user_hourly_limit = $11, updated_by = $12, price_input_per_m = $13::numeric, price_output_per_m = $14::numeric, connection_name = $15, updated_at = now()",
    )
    .bind(i.enabled)
    .bind(&i.provider)
    .bind(&url)
    .bind(&model)
    .bind(&env)
    .bind(&cipher)
    .bind(&extra)
    .bind(i.monthly_request_cap)
    .bind(allow_private)
    .bind(i.max_tokens)
    .bind(i.user_hourly_limit)
    .bind(actor.user_id)
    .bind(&price_in)
    .bind(&price_out)
    .bind(&connection_name)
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
            metadata: json!({ "enabled": i.enabled, "provider": i.provider, "model": model, "base_url": url, "cap": i.monthly_request_cap, "key": key_action, "key_env": env, "extra_header": extra }),
        },
    )
    .await?;
    get_settings(c).await
}

/// The saved row for the caller's organisation, for "Connect" and "Test connection" to reuse the stored key.
pub async fn saved(c: &mut PgConnection) -> Result<Option<Row>, ApiError> {
    Ok(
        sqlx::query_as(concat!("SELECT ", cols!(), " FROM ai_settings"))
            .fetch_optional(c)
            .await?,
    )
}

/// Audits a connect or test (who tried which provider and whether it worked; never a key).
pub async fn record_probe(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    action: &'static str,
    provider: &str,
    ok: bool,
) -> Result<(), ApiError> {
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action,
            entity_type: "ai_settings",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "provider": provider, "ok": ok }),
        },
    )
    .await?;
    Ok(())
}
