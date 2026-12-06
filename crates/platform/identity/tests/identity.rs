use atlas_identity::{find_user, AuthError, Verifier};
use jsonwebtoken::{encode, jwk::JwkSet, Algorithm, EncodingKey, Header};
use serde_json::json;
use sqlx::PgPool;
use std::time::{SystemTime, UNIX_EPOCH};

// TEST-ONLY key pair: never used outside tests.
const KEY: &[u8] = include_bytes!("fixtures/test_key.pem");
const JWKS: &str = include_str!("fixtures/jwks.json");
const ISS: &str = "http://idp.test/realms/atlas";
const AUD: &str = "atlas-api";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn token(kid: &str, iss: &str, aud: &str, exp_offset: i64, key: &[u8]) -> String {
    let mut h = Header::new(Algorithm::RS256);
    h.kid = Some(kid.into());
    let claims =
        json!({ "iss": iss, "aud": aud, "sub": "user-1", "exp": now() as i64 + exp_offset });
    encode(&h, &claims, &EncodingKey::from_rsa_pem(key).unwrap()).unwrap()
}

fn verifier() -> Verifier {
    Verifier::with_keys(
        ISS.into(),
        AUD.into(),
        serde_json::from_str::<JwkSet>(JWKS).unwrap(),
    )
}

#[tokio::test]
async fn accepts_valid_token_and_rejects_bad_ones() {
    let v = verifier();
    let ok = v
        .verify(&token("test-key", ISS, AUD, 300, KEY))
        .await
        .unwrap();
    assert_eq!((ok.iss.as_str(), ok.sub.as_str()), (ISS, "user-1"));

    // Each of these must fail: expired (beyond the 60s default leeway), wrong audience, wrong
    // issuer, unknown key id, and a token signed by a different key.
    let other = include_bytes!("fixtures/other_key.pem");
    for bad in [
        token("test-key", ISS, AUD, -3600, KEY),
        token("test-key", ISS, "someone-else", 300, KEY),
        token("test-key", "http://evil/realms/x", AUD, 300, KEY),
        token("nope", ISS, AUD, 300, KEY),
        token("test-key", ISS, AUD, 300, other),
    ] {
        assert!(v.verify(&bad).await.is_err());
    }
    assert!(matches!(
        v.verify("not.a.jwt").await,
        Err(AuthError::Invalid(_))
    ));
}

#[tokio::test]
async fn fetches_keys_from_the_issuer_on_first_use() {
    let app = axum::Router::new().route("/jwks", axum::routing::get(|| async { JWKS }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/jwks", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let v = Verifier::from_url(ISS.into(), AUD.into(), url);
    assert!(v
        .verify(&token("test-key", ISS, AUD, 300, KEY))
        .await
        .is_ok());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn user_lookup_returns_tenant_from_the_row(pool: PgPool) {
    let t: uuid::Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, $2, 'user-1') RETURNING id",
    )
    .bind(t)
    .bind(ISS)
    .fetch_one(&pool)
    .await
    .unwrap();

    let u = find_user(&pool, ISS, "user-1").await.unwrap().unwrap();
    assert_eq!((u.id, u.tenant_id, u.active), (id, t, true));
    sqlx::query("UPDATE users SET active = false WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        !find_user(&pool, ISS, "user-1")
            .await
            .unwrap()
            .unwrap()
            .active
    );
    assert!(find_user(&pool, ISS, "stranger").await.unwrap().is_none());
    assert!(find_user(&pool, "http://other-issuer", "user-1")
        .await
        .unwrap()
        .is_none());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn permissions_come_from_roles_and_cannot_cross_tenants(pool: PgPool) {
    let ta: uuid::Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let tb: uuid::Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('B') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let user: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, $2, 'u') RETURNING id",
    )
    .bind(ta)
    .bind(ISS)
    .fetch_one(&pool)
    .await
    .unwrap();
    let role_a: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'viewer') RETURNING id",
    )
    .bind(ta)
    .fetch_one(&pool)
    .await
    .unwrap();
    let role_b: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'viewer') RETURNING id",
    )
    .bind(tb)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_permissions VALUES ($1, $2, 'company.read')")
        .bind(ta)
        .bind(role_a)
        .execute(&pool)
        .await
        .unwrap();

    // No role yet: no permissions.
    assert!(atlas_identity::permissions(&pool, ta, user)
        .await
        .unwrap()
        .is_empty());
    sqlx::query("INSERT INTO user_roles VALUES ($1, $2, $3)")
        .bind(ta)
        .bind(user)
        .bind(role_a)
        .execute(&pool)
        .await
        .unwrap();
    let got = atlas_identity::permissions(&pool, ta, user).await.unwrap();
    assert_eq!(got, ["company.read".to_string()].into());

    // A role from another tenant cannot be assigned (composite FK), even by the owner role.
    let cross = sqlx::query("INSERT INTO user_roles VALUES ($1, $2, $3)")
        .bind(ta)
        .bind(user)
        .bind(role_b)
        .execute(&pool)
        .await;
    assert!(cross.is_err());
    // And asking under the wrong tenant yields nothing (RLS hides the rows).
    assert!(atlas_identity::permissions(&pool, tb, user)
        .await
        .unwrap()
        .is_empty());
}

// Keycloak's Admin API, played by a small local server so the provisioner's requests and error handling are checked.
mod provisioning {
    use atlas_identity::{temporary_password, ProvisionError, Provisioner};
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        routing::{post, put},
        Json, Router,
    };
    use std::sync::{Arc, Mutex};

    type Log = Arc<Mutex<Vec<String>>>;

    async fn serve(create_status: u16) -> (String, Log) {
        let log: Log = Default::default();
        async fn token(State(l): State<Log>) -> Json<serde_json::Value> {
            l.lock().unwrap().push("token".into());
            Json(serde_json::json!({ "access_token": "svc-token" }))
        }
        let create = move |State(l): State<Log>, h: HeaderMap, Json(b): Json<serde_json::Value>| async move {
            assert_eq!(h["authorization"], "Bearer svc-token");
            l.lock().unwrap().push(format!(
                "create {} temporary={} actions={}",
                b["email"], b["credentials"][0]["temporary"], b["requiredActions"]
            ));
            match create_status {
                201 => (
                    StatusCode::CREATED,
                    [("location", "http://kc/admin/realms/atlas/users/new-id-1")],
                )
                    .into_response_parts(),
                s => (StatusCode::from_u16(s).unwrap(), [("location", "")]).into_response_parts(),
            }
        };
        let app = Router::new()
            .route("/realms/atlas/protocol/openid-connect/token", post(token))
            .route("/admin/realms/atlas/users", post(create))
            .route(
                "/admin/realms/atlas/users/{id}",
                put(
                    |State(l): State<Log>, Json(b): Json<serde_json::Value>| async move {
                        l.lock().unwrap().push(format!("update {b}"));
                        StatusCode::NO_CONTENT
                    },
                ),
            )
            .route(
                "/admin/realms/atlas/users/{id}/logout",
                post(|State(l): State<Log>| async move {
                    l.lock().unwrap().push("logout".into());
                    StatusCode::NO_CONTENT
                }),
            )
            .with_state(log.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://127.0.0.1:{port}/realms/atlas"), log)
    }

    trait Parts {
        fn into_response_parts(self) -> (StatusCode, HeaderMap);
    }
    impl<const N: usize> Parts for (StatusCode, [(&'static str, &'static str); N]) {
        fn into_response_parts(self) -> (StatusCode, HeaderMap) {
            let mut h = HeaderMap::new();
            for (k, v) in self.1 {
                if !v.is_empty() {
                    h.insert(k, v.parse().unwrap());
                }
            }
            (self.0, h)
        }
    }

    #[tokio::test]
    async fn creates_an_account_that_must_change_its_password() {
        let (issuer, log) = serve(201).await;
        let p = Provisioner::new(&issuer, "svc".into(), "secret".into()).unwrap();
        let id = p
            .create_user("dana@a.test", "Dana Doe", "pw-1")
            .await
            .unwrap();
        assert_eq!(id, "new-id-1");
        let l = log.lock().unwrap().join("|");
        assert!(
            l.contains("token")
                && l.contains(r#"create "dana@a.test" temporary=true actions=["UPDATE_PASSWORD"]"#),
            "{l}"
        );
    }

    #[tokio::test]
    async fn an_existing_account_is_a_conflict_never_reused() {
        let (issuer, _) = serve(409).await;
        let p = Provisioner::new(&issuer, "svc".into(), "secret".into()).unwrap();
        assert!(matches!(
            p.create_user("bob@globex.test", "Bob G", "pw").await,
            Err(ProvisionError::Exists)
        ));
    }

    #[tokio::test]
    async fn disabling_also_ends_sessions_and_an_unreachable_provider_is_reported() {
        let (issuer, log) = serve(201).await;
        let p = Provisioner::new(&issuer, "svc".into(), "secret".into()).unwrap();
        p.set_enabled("u1", false).await.unwrap();
        let l = log.lock().unwrap().join("|");
        assert!(
            l.contains(r#"update {"enabled":false}"#) && l.contains("logout"),
            "{l}"
        );
        p.set_enabled("u1", true).await.unwrap();
        assert_eq!(
            log.lock()
                .unwrap()
                .iter()
                .filter(|e| *e == "logout")
                .count(),
            1,
            "enabling does not log out"
        );

        let down =
            Provisioner::new("http://127.0.0.1:1/realms/atlas", "svc".into(), "s".into()).unwrap();
        assert!(matches!(
            down.create_user("x@a.test", "X Y", "pw").await,
            Err(ProvisionError::Unavailable(_))
        ));
    }

    #[test]
    fn temporary_passwords_are_long_and_different() {
        let (a, b) = (temporary_password(), temporary_password());
        assert_ne!(a, b);
        assert!(a.len() >= 27 && a.matches('-').count() == 3, "{a}");
    }
}
