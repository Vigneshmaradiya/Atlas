//! A person's own signature image (ADR 0060). Set and removed only for the acting user; read back only through
//! document-scoped endpoints in the API, which release it for people who prepared or approved that document.
use crate::audit;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use sqlx::PgConnection;
use uuid::Uuid;

/// The largest signature accepted, in bytes.
pub const MAX_SIGNATURE_BYTES: usize = 200 * 1024;

/// The image type, read from the bytes (never from a header): PNG or JPEG, 1 byte to 200 KB.
pub fn sniff_signature(bytes: &[u8]) -> Result<&'static str, ApiError> {
    if bytes.is_empty() {
        return Err(ApiError::Validation("the signature is empty".into()));
    }
    if bytes.len() > MAX_SIGNATURE_BYTES {
        return Err(ApiError::Validation(
            "the signature must be at most 200 KB".into(),
        ));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Ok("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else {
        Err(ApiError::Validation(
            "the signature must be a PNG or JPEG image".into(),
        ))
    }
}

/// Stores the caller's own signature, replacing any earlier one. Audited in the same transaction.
pub async fn set_own(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let kind = sniff_signature(bytes)?;
    sqlx::query(
        "INSERT INTO user_signatures (tenant_id, user_id, content_type, bytes)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
         ON CONFLICT (tenant_id, user_id) DO UPDATE SET content_type = $2, bytes = $3, updated_at = now()",
    )
    .bind(actor.user_id)
    .bind(kind)
    .bind(bytes)
    .execute(&mut *c)
    .await?;
    audit(
        c,
        actor,
        "user.signature_set",
        actor.user_id,
        serde_json::json!({ "content_type": kind, "size": bytes.len() }),
    )
    .await
}

/// Removes the caller's own signature; 404 when there is none.
pub async fn remove_own(c: &mut PgConnection, actor: &Actor<'_>) -> Result<(), ApiError> {
    let n = sqlx::query("DELETE FROM user_signatures WHERE user_id = $1")
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("signature"));
    }
    audit(
        c,
        actor,
        "user.signature_removed",
        actor.user_id,
        serde_json::json!({}),
    )
    .await
}

/// One person's stored signature (content type and bytes). Callers must already have decided the viewer may see it.
pub async fn get(c: &mut PgConnection, user: Uuid) -> Result<Option<(String, Vec<u8>)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT content_type, bytes FROM user_signatures WHERE user_id = $1")
            .bind(user)
            .fetch_optional(c)
            .await?,
    )
}
