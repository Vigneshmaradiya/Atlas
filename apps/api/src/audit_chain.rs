//! HTTP layer for the ledger hash chains (ADR 0028): current heads, and verification on demand.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::system::ErrorBody;
use atlas_audit::{chain, Actor};
use atlas_errors::ApiError;
use axum::{extract::State, Extension, Json};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct VerifyResult {
    pub ok: bool,
    pub rows_checked: i64,
    pub verified_at: String,
    /// The first break (seq, entry id, reason, expected and stored hash), empty when ok.
    #[schema(value_type = Object)]
    pub detail: serde_json::Value,
}

#[derive(Serialize, ToSchema)]
pub struct ChainStatus {
    /// `audit`, or `journal:<company id>`.
    pub chain: String,
    /// Rows chained so far: how many entries the head covers.
    pub last_seq: i64,
    /// Lower-case hex SHA-256; store it outside the database (see docs/operations/audit-chain.md).
    pub last_hash: String,
    pub chain_started_at: String,
    pub updated_at: String,
    pub last_verified: Option<VerifyResult>,
}

pub(crate) async fn status_of(s: &AppState, user: &AuthUser) -> Result<Vec<ChainStatus>, ApiError> {
    let mut tx = s.tenant_tx(user).await?;
    let heads = chain::heads(&mut tx, Some(user.tenant_id)).await?;
    let last: Vec<(String, bool, i64, String, serde_json::Value)> = sqlx::query_as(
        "SELECT DISTINCT ON (chain) chain, ok, rows_checked, to_char(verified_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), detail
           FROM ledger_chain_verifications ORDER BY chain, verified_at DESC",
    )
    .fetch_all(&mut *tx)
    .await?;
    Ok(heads
        .into_iter()
        .map(|h| {
            let last_verified = last.iter().find(|l| l.0 == h.chain).map(|l| VerifyResult {
                ok: l.1,
                rows_checked: l.2,
                verified_at: l.3.clone(),
                detail: l.4.clone(),
            });
            ChainStatus {
                chain: h.chain,
                last_seq: h.last_seq,
                last_hash: h.last_hash,
                chain_started_at: h.chain_started_at,
                updated_at: h.updated_at,
                last_verified,
            }
        })
        .collect())
}

/// Current head of the audit chain and of each company's journal chain, with the last recorded verification. Needs `audit.read`.
#[utoipa::path(get, path = "/audit/chain/status", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ChainStatus>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn status(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ChainStatus>>, ApiError> {
    user.require("audit.read", Scope::Tenant)?;
    Ok(Json(status_of(&s, &user).await?))
}

/// Recomputes every chain of the caller's tenant from the stored data (read only, one snapshot per chain) and records the
/// result. Linear in the number of rows: on a large ledger prefer `atlas-api audit verify-chain`. Needs `audit.read`.
#[utoipa::path(post, path = "/audit/chain/verify", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ChainStatus>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn verify(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<Vec<ChainStatus>>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "audit.read",
        Scope::Tenant,
        "audit_chain.verify",
    )
    .await?;
    let chains: Vec<String> = {
        let mut tx = s.tenant_tx(&user).await?;
        chain::heads(&mut tx, Some(user.tenant_id))
            .await?
            .into_iter()
            .map(|h| h.chain)
            .collect()
    };
    let mut reports = Vec::new();
    for ch in &chains {
        let mut t = s.pool.begin().await?;
        reports.push(chain::verify(&mut t, user.tenant_id, ch, true).await?);
        t.rollback().await?;
    }
    // The scan wrote nothing; the outcome is recorded afterwards, in its own transaction, with its audit entry.
    let mut tx = s.tenant_tx(&user).await?;
    for r in &reports {
        sqlx::query(
            "INSERT INTO ledger_chain_verifications (tenant_id, chain, ok, rows_checked, detail, verified_by)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(user.tenant_id)
        .bind(&r.chain)
        .bind(r.ok)
        .bind(r.rows_checked)
        .bind(serde_json::to_value(&r.first_break).unwrap_or_default())
        .bind(user.user_id)
        .execute(&mut *tx)
        .await?;
    }
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
    .record(
        &mut tx,
        "audit_chain.verified",
        "ledger_chain",
        user.tenant_id,
        serde_json::json!({ "chains": reports.len(), "broken": reports.iter().filter(|r| !r.ok).count() }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(status_of(&s, &user).await?))
}

/// The numbering audit of the caller's tenant (ADR 0029): for every legal series and fiscal year, whether the issued numbers
/// form 1..N with no gap and no duplicate. Read only. Needs `audit.read`.
#[utoipa::path(get, path = "/audit/numbering/status", operation_id = "numbering_status", security(("bearer" = [])), responses(
    (status = 200, body = atlas_finance::fiscal::NumberingReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn numbering_status(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<atlas_finance::fiscal::NumberingReport>, ApiError> {
    user.require("audit.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::fiscal::audit(&mut tx, user.tenant_id, None).await?,
    ))
}
