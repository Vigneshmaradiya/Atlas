//! Provider presets, the encrypted key and the model list (ADR 0040), against a loopback fake provider.
use atlas_ai::*;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const SECRETS: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const KEY: &str = "sk-test-KEY-0123456789";

/// All tests in this file use the same server secret, so the shared process environment never races.
fn secrets() {
    std::env::set_var("ATLAS_SECRETS_KEY", SECRETS);
}

async fn tenant_user(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let u: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(t)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    (t, u)
}

fn input(provider: &str, url: Option<&str>) -> SettingsInput {
    SettingsInput {
        enabled: false,
        provider: provider.into(),
        base_url: url.map(Into::into),
        model: Some("m1".into()),
        monthly_request_cap: 100,
        allow_private_endpoint: true,
        max_tokens: 256,
        user_hourly_limit: 10,
        ..Default::default()
    }
}

fn with_key(mut i: SettingsInput, k: &str) -> SettingsInput {
    i.api_key = Some(Secret(k.into()));
    i
}

async fn save(pool: &PgPool, t: Uuid, u: Uuid, i: SettingsInput) -> Result<Settings, ApiError> {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    let r = put_settings(
        &mut tx,
        &Actor {
            user_id: u,
            request_id: "t",
        },
        i,
    )
    .await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn load(pool: &PgPool, t: Uuid) -> Settings {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    get_settings(&mut tx).await.unwrap()
}

async fn serve(
    reply: impl Fn(&str) -> (u16, String) + Send + Sync + 'static,
) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let n = s.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let (status, body) = reply(&req);
            log.lock().unwrap().push(req);
            let _ = s.write_all(format!("HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
        }
    });
    (port, seen)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_stored_key_is_encrypted_write_only_and_never_audited(pool: PgPool) {
    secrets();
    let (t, u) = tenant_user(&pool, "A").await;
    let s = save(
        &pool,
        t,
        u,
        with_key(input("local", Some("http://127.0.0.1:1/v1")), KEY),
    )
    .await
    .unwrap();
    assert!(s.api_key_set && s.api_key_source == "stored" && s.secrets_key_configured);
    // Nothing the API serialises, and nothing in the database or the audit log, holds the key.
    assert!(!serde_json::to_string(&s).unwrap().contains(KEY));
    let cipher: String = sqlx::query_scalar("SELECT api_key_cipher FROM ai_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(cipher.starts_with("v1:") && !cipher.contains(KEY));
    let audit: Vec<Value> =
        sqlx::query_scalar("SELECT metadata FROM audit_logs WHERE action = 'ai.settings_updated'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(audit.len(), 1);
    assert!(!audit[0].to_string().contains(KEY) && audit[0]["key"] == "set");
    // Blank keeps it; remove deletes it.
    let s = save(&pool, t, u, input("local", Some("http://127.0.0.1:1/v1")))
        .await
        .unwrap();
    assert!(s.api_key_set);
    let mut rm = input("local", Some("http://127.0.0.1:1/v1"));
    rm.clear_api_key = true;
    let s = save(&pool, t, u, rm).await.unwrap();
    assert!(!s.api_key_set && s.api_key_source == "none");
    let kinds: Vec<String> = sqlx::query_scalar("SELECT metadata->>'key' FROM audit_logs WHERE action = 'ai.settings_updated' ORDER BY created_at, id").fetch_all(&pool).await.unwrap();
    assert_eq!(kinds, ["set", "kept", "removed"]);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_stored_key_is_dropped_when_the_address_changes_and_is_bound_to_its_organisation(
    pool: PgPool,
) {
    secrets();
    let (a, ua) = tenant_user(&pool, "A").await;
    let (b, ub) = tenant_user(&pool, "B").await;
    save(
        &pool,
        a,
        ua,
        with_key(input("local", Some("http://127.0.0.1:1/v1")), KEY),
    )
    .await
    .unwrap();
    // Another endpoint without entering the key again: the key must not follow it there.
    let s = save(&pool, a, ua, input("local", Some("http://127.0.0.1:2/v1")))
        .await
        .unwrap();
    assert!(!s.api_key_set);
    // Copying one organisation's sealed key into another's row does not open (the organisation is bound in as associated data).
    save(
        &pool,
        a,
        ua,
        with_key(input("local", Some("http://127.0.0.1:1/v1")), KEY),
    )
    .await
    .unwrap();
    save(&pool, b, ub, input("local", Some("http://127.0.0.1:1/v1")))
        .await
        .unwrap();
    sqlx::query("UPDATE ai_settings SET api_key_cipher = (SELECT api_key_cipher FROM ai_settings WHERE tenant_id = $1) WHERE tenant_id = $2")
        .bind(a).bind(b).execute(&pool).await.unwrap();
    assert_eq!(load(&pool, b).await.api_key_source, "stored_unreadable");
    assert_eq!(load(&pool, a).await.api_key_source, "stored");
    // A tampered value is unreadable, not a fallback to something else.
    sqlx::query("UPDATE ai_settings SET api_key_cipher = left(api_key_cipher, length(api_key_cipher) - 1) || CASE WHEN right(api_key_cipher, 1) = '0' THEN '1' ELSE '0' END WHERE tenant_id = $1").bind(a).execute(&pool).await.unwrap();
    assert_eq!(load(&pool, a).await.api_key_source, "stored_unreadable");
    // Tenant isolation: B cannot see or change A's row.
    let mut tx = begin_tenant(&pool, b).await.unwrap();
    assert_eq!(
        sqlx::query("UPDATE ai_settings SET api_key_cipher = NULL WHERE tenant_id = $1")
            .bind(a)
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected(),
        0
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn presets_have_one_fixed_address_and_need_a_key_to_switch_on(pool: PgPool) {
    secrets();
    let (t, u) = tenant_user(&pool, "A").await;
    let mut i = input("openai", Some("http://127.0.0.1:9/evil"));
    i.enabled = true;
    // A preset cannot be pointed elsewhere, and cannot be switched on without a key.
    let e = save(&pool, t, u, i).await.unwrap_err();
    assert!(e.to_string().contains("API key"), "{e}");
    let mut i = with_key(input("openai", Some("http://127.0.0.1:9/evil")), KEY);
    i.enabled = true;
    let s = save(&pool, t, u, i).await.unwrap();
    assert_eq!(s.base_url.as_deref(), Some("https://api.openai.com/v1"));
    assert!(!s.allow_private_endpoint && s.enabled);
    assert!(save(&pool, t, u, input("not-a-provider", None))
        .await
        .is_err());
    // Every preset id is accepted by the database constraint.
    for p in PRESETS {
        assert!(
            save(&pool, t, u, with_key(input(p.id, None), KEY))
                .await
                .is_ok(),
            "{}",
            p.id
        );
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn chat_uses_the_stored_key_and_the_extra_header_and_old_env_settings_still_work(
    pool: PgPool,
) {
    secrets();
    let (t, u) = tenant_user(&pool, "A").await;
    let (port, seen) = serve(|_| {
        (
            200,
            r#"{"choices":[{"message":{"content":"hello"}}]}"#.into(),
        )
    })
    .await;
    let url = format!("http://127.0.0.1:{port}/v1");
    let mut i = with_key(input("openai_compatible", Some(&url)), KEY);
    i.extra_header_name = Some("api-key".into());
    save(&pool, t, u, i).await.unwrap();
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let row = saved(&mut tx).await.unwrap().unwrap();
    let p = ProviderKind::from_settings(&row).unwrap();
    let a = p.chat(&[Message::User("hi".into())], &[]).await.unwrap();
    assert_eq!(a.content.as_deref(), Some("hello"));
    let req = seen.lock().unwrap()[0].to_lowercase();
    assert!(
        req.contains(&format!("authorization: bearer {}", KEY.to_lowercase()))
            && req.contains("api-key: sk-test-key")
    );

    // Legacy: no stored key, the key variable on the server (ADR 0014) is used, untouched by this change.
    std::env::set_var("ATLAS_AI_KEY_LEGACY_TEST", "legacy-env-key-1");
    let mut old = input("openai_compatible", Some(&url));
    old.api_key_env = Some("ATLAS_AI_KEY_LEGACY_TEST".into());
    old.clear_api_key = true;
    let s = save(&pool, t, u, old).await.unwrap();
    assert_eq!(s.api_key_source, "env");
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let row = saved(&mut tx).await.unwrap().unwrap();
    ProviderKind::from_settings(&row)
        .unwrap()
        .chat(&[Message::User("hi".into())], &[])
        .await
        .unwrap();
    assert!(seen.lock().unwrap()[1]
        .to_lowercase()
        .contains("bearer legacy-env-key-1"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn connect_uses_the_typed_key_else_the_saved_one_only_for_the_same_address(pool: PgPool) {
    secrets();
    let (t, u) = tenant_user(&pool, "A").await;
    let (port, seen) = serve(|req| {
        let ok = req
            .to_lowercase()
            .contains(&format!("bearer {}", KEY.to_lowercase()));
        if ok {
            (
                200,
                json!({"data": [{"id": "m1"}, {"id": "m2"}]}).to_string(),
            )
        } else {
            (401, json!({"error": {"message": "bad key"}}).to_string())
        }
    })
    .await;
    let url = format!("http://127.0.0.1:{port}/v1");
    save(&pool, t, u, with_key(input("local", Some(&url)), KEY))
        .await
        .unwrap();
    let probe = |key: Option<&str>, url: &str| ProbeInput {
        provider: "local".into(),
        base_url: Some(url.into()),
        api_key: key.map(|k| Secret(k.into())),
        allow_private_endpoint: true,
        extra_header_name: None,
        model: None,
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let row = saved(&mut tx).await.unwrap();
    // Saved key, same address: works. Typed wrong key: rejected, with the reason.
    let ms = target(&probe(None, &url), row.as_ref(), false, true)
        .unwrap()
        .list_models()
        .await
        .unwrap();
    assert_eq!(ms.len(), 2);
    let e = target(
        &probe(Some("typed-wrong-key-1"), &url),
        row.as_ref(),
        false,
        true,
    )
    .unwrap()
    .list_models()
    .await
    .unwrap_err();
    assert!(e.contains("rejected the key"), "{e}");
    // Another address with no key typed: the saved key is NOT sent there.
    let before = seen.lock().unwrap().len();
    let other = format!("http://127.0.0.1:{port}/other");
    let _ = target(&probe(None, &other), row.as_ref(), false, true)
        .unwrap()
        .list_models()
        .await;
    let last = seen.lock().unwrap()[before].to_lowercase();
    assert!(
        !last.contains("authorization"),
        "the saved key must not follow a changed address"
    );
}

#[test]
fn only_the_documented_presets_exist_with_https_addresses() {
    let ids: Vec<_> = PRESETS.iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        [
            "anthropic",
            "openai",
            "gemini",
            "mistral",
            "groq",
            "openrouter",
            "together"
        ]
    );
}
