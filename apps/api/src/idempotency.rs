//! Generic `Idempotency-Key` for create endpoints (ADR 0024). Optional: without the header nothing changes.
//!
//! The handler reads its body with `IdemJson`, authorizes, opens its tenant transaction, then calls `Idem::begin`
//! (claims the key or replays the stored answer), does its work, and ends with `Idem::finish` (stores the answer)
//! before committing. The claim, the work and the stored answer commit or roll back together.
use atlas_errors::ApiError;
use axum::{
    body::Bytes,
    extract::{FromRequest, Request},
    http::{header::HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::atomic::Ordering;

/// What the extractor learned about the request, kept for `begin`/`finish`.
pub struct Idem {
    key: Option<String>,
    /// `POST /sales-orders/<id>/deliveries`: the method and the real path, so one key on two orders is two requests.
    scope: String,
    /// The body as JSON, compared with the stored one to catch a reused key.
    request: Value,
}

/// The JSON body plus the idempotency context. Use as `IdemJson(body, idem): IdemJson<Input>`.
pub struct IdemJson<T>(pub T, pub Idem);

/// Same alphabet as the `idempotency_keys.key` CHECK, so a bad key is a 422 and not a database error.
fn valid_key(k: &str) -> bool {
    (1..=64).contains(&k.len())
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for IdemJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        let key = match req.headers().get("idempotency-key") {
            None => None,
            Some(v) => Some(
                v.to_str()
                    .ok()
                    .filter(|v| valid_key(v))
                    .ok_or_else(|| {
                        ApiError::Validation(
                            "Idempotency-Key must be 1-64 characters: letters, digits, _ . : -"
                                .into(),
                        )
                    })?
                    .to_owned(),
            ),
        };
        let scope = format!("{} {}", req.method(), req.uri().path());
        let bytes = Bytes::from_request(req, state).await.map_err(|e| {
            if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiError::PayloadTooLarge
            } else {
                ApiError::Validation(e.body_text())
            }
        })?;
        let bad = |e: serde_json::Error| {
            ApiError::Validation(format!("Failed to parse the request body as JSON: {e}"))
        };
        // The typed value is parsed from the bytes (exact numbers); the Value is only for comparing two requests.
        let body = serde_json::from_slice(&bytes).map_err(bad)?;
        let request = if key.is_some() {
            serde_json::from_slice(&bytes).map_err(bad)?
        } else {
            Value::Null
        };
        Ok(Self(
            body,
            Idem {
                key,
                scope,
                request,
            },
        ))
    }
}

/// `begin`'s answer: do the work, or return this response instead.
pub enum Begin {
    Run(Idem),
    Replay(Response),
}

impl Idem {
    /// Claims the key inside the caller's transaction. Call it after the permission check, so nobody can replay a
    /// response they could not have created. A concurrent request with the same key waits here for the first to commit.
    pub async fn begin(self, c: &mut PgConnection) -> Result<Begin, ApiError> {
        let Some(key) = &self.key else {
            return Ok(Begin::Run(self));
        };
        // A key past its 24 h window is forgotten.
        sqlx::query(
            "DELETE FROM idempotency_keys WHERE scope = $1 AND key = $2 AND expires_at < now()",
        )
        .bind(&self.scope)
        .bind(key)
        .execute(&mut *c)
        .await?;
        let inserted = sqlx::query(
            "INSERT INTO idempotency_keys (tenant_id, scope, key, request, expires_at)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, now() + interval '24 hours')
             ON CONFLICT DO NOTHING",
        )
        .bind(&self.scope)
        .bind(key)
        .bind(&self.request)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if inserted == 1 {
            return Ok(Begin::Run(self));
        }
        let (stored, status, body): (Value, Option<i16>, Option<Value>) = sqlx::query_as(
            "SELECT request, response_status, response_body FROM idempotency_keys WHERE scope = $1 AND key = $2",
        )
        .bind(&self.scope)
        .bind(key)
        .fetch_one(&mut *c)
        .await?;
        if stored != self.request {
            return Err(ApiError::Validation(
                "this Idempotency-Key was already used for a different request".into(),
            ));
        }
        let (Some(status), Some(body)) = (status, body) else {
            return Err(ApiError::Conflict(
                "this Idempotency-Key is already in use".into(),
            ));
        };
        crate::hardening::metrics()
            .idempotency_replays
            .fetch_add(1, Ordering::Relaxed);
        let mut res = (
            StatusCode::from_u16(status as u16).map_err(ApiError::internal)?,
            Json(body),
        )
            .into_response();
        res.headers_mut().insert(
            HeaderName::from_static("idempotent-replay"),
            HeaderValue::from_static("true"),
        );
        Ok(Begin::Replay(res))
    }

    /// Stores the answer with the claim (same transaction) and returns it as the response.
    pub async fn finish<T: Serialize>(
        self,
        c: &mut PgConnection,
        status: StatusCode,
        out: &T,
    ) -> Result<Response, ApiError> {
        let body = serde_json::to_value(out).map_err(ApiError::internal)?;
        if let Some(key) = &self.key {
            sqlx::query(
                "UPDATE idempotency_keys SET response_status = $3, response_body = $4 WHERE scope = $1 AND key = $2",
            )
            .bind(&self.scope)
            .bind(key)
            .bind(status.as_u16() as i16)
            .bind(&body)
            .execute(c)
            .await?;
        }
        Ok((status, Json(body)).into_response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::PgPool;
    use uuid::Uuid;

    fn idem(key: &str, scope: &str, request: Value) -> Idem {
        Idem {
            key: Some(key.into()),
            scope: scope.into(),
            request,
        }
    }

    async fn tenant(pool: &PgPool, name: &str) -> Uuid {
        sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// One request: claim, "work", store, commit. Returns the replayed body when it was a replay.
    async fn call(pool: &PgPool, t: Uuid, i: Idem) -> Result<Option<Value>, ApiError> {
        let mut tx = atlas_database::begin_tenant(pool, t).await.unwrap();
        match i.begin(&mut tx).await? {
            Begin::Replay(res) => {
                assert_eq!(res.headers()["idempotent-replay"], "true");
                let b = axum::body::to_bytes(res.into_body(), 1 << 20)
                    .await
                    .unwrap();
                Ok(Some(serde_json::from_slice(&b).unwrap()))
            }
            Begin::Run(i) => {
                i.finish(&mut tx, StatusCode::CREATED, &serde_json::json!({"n": 1}))
                    .await?;
                tx.commit().await.unwrap();
                Ok(None)
            }
        }
    }

    #[test]
    fn key_format() {
        assert!(valid_key("abc-1_2.3:4"));
        assert!(!valid_key(""));
        assert!(!valid_key("has space"));
        assert!(!valid_key(&"a".repeat(65)));
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn replays_same_request_and_rejects_a_changed_one(pool: PgPool) {
        let t = tenant(&pool, "A").await;
        let req = serde_json::json!({"a": 1});
        assert!(call(&pool, t, idem("k1", "POST /x", req.clone()))
            .await
            .unwrap()
            .is_none());
        let replay = call(&pool, t, idem("k1", "POST /x", req.clone()))
            .await
            .unwrap();
        assert_eq!(replay, Some(serde_json::json!({"n": 1})));
        let changed = call(&pool, t, idem("k1", "POST /x", serde_json::json!({"a": 2}))).await;
        assert!(matches!(changed, Err(ApiError::Validation(m)) if m.contains("different request")));
        // Same key, same body, another path (another order): its own request.
        assert!(call(&pool, t, idem("k1", "POST /y", req))
            .await
            .unwrap()
            .is_none());
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn keys_are_per_tenant_and_expire(pool: PgPool) {
        let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
        let req = serde_json::json!({});
        assert!(call(&pool, a, idem("k", "POST /x", req.clone()))
            .await
            .unwrap()
            .is_none());
        // Tenant B cannot see A's key: it runs.
        assert!(call(&pool, b, idem("k", "POST /x", req.clone()))
            .await
            .unwrap()
            .is_none());
        // RLS, not just the key: inside B's tenant transaction only B's row is visible.
        let mut tx = atlas_database::begin_tenant(&pool, b).await.unwrap();
        let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM idempotency_keys")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(seen, 1);
        drop(tx);
        // After the 24 h window the key is forgotten and runs again.
        sqlx::query("UPDATE idempotency_keys SET expires_at = now() - interval '1 second' WHERE tenant_id = $1")
            .bind(a)
            .execute(&pool)
            .await
            .unwrap();
        assert!(call(&pool, a, idem("k", "POST /x", req.clone()))
            .await
            .unwrap()
            .is_none());
        assert!(call(&pool, a, idem("k", "POST /x", req))
            .await
            .unwrap()
            .is_some());
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn a_rolled_back_attempt_leaves_no_claim(pool: PgPool) {
        let t = tenant(&pool, "A").await;
        let req = serde_json::json!({});
        let mut tx = atlas_database::begin_tenant(&pool, t).await.unwrap();
        assert!(matches!(
            idem("k", "POST /x", req.clone())
                .begin(&mut tx)
                .await
                .unwrap(),
            Begin::Run(_)
        ));
        drop(tx); // the work failed
        assert!(call(&pool, t, idem("k", "POST /x", req))
            .await
            .unwrap()
            .is_none());
    }
}
