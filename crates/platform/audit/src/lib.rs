//! Audit trail: who did what to which record, written in the same transaction as the change.
use sqlx::PgConnection;
use uuid::Uuid;

/// Who is acting and under which request, handed to domain functions that audit their own writes.
pub struct Actor<'a> {
    pub user_id: Uuid,
    pub request_id: &'a str,
}

pub struct Entry<'a> {
    pub actor: Option<Uuid>,
    pub action: &'a str,      // e.g. "company.created"
    pub entity_type: &'a str, // e.g. "company"
    pub entity_id: Option<Uuid>,
    pub request_id: Option<&'a str>,
    pub metadata: serde_json::Value,
}

/// Appends an entry on the caller's transaction (from `begin_tenant`), so it commits or rolls
/// back with the change it describes. The tenant is read from the transaction's own
/// `app.tenant_id`, so an entry can't be attributed to a different tenant than the change.
pub async fn record(conn: &mut PgConnection, e: Entry<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO audit_logs (tenant_id, actor_user_id, action, entity_type, entity_id, request_id, metadata)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6)",
    )
    .bind(e.actor)
    .bind(e.action)
    .bind(e.entity_type)
    .bind(e.entity_id)
    .bind(e.request_id)
    .bind(e.metadata)
    .execute(conn)
    .await?;
    Ok(())
}

impl Actor<'_> {
    /// Records `action` on `entity` for this actor (see [`record`]).
    pub async fn record(
        &self,
        conn: &mut PgConnection,
        action: &str,
        entity_type: &str,
        entity_id: Uuid,
        metadata: serde_json::Value,
    ) -> Result<(), sqlx::Error> {
        record(
            conn,
            Entry {
                actor: Some(self.user_id),
                action,
                entity_type,
                entity_id: Some(entity_id),
                request_id: Some(self.request_id),
                metadata,
            },
        )
        .await
    }
}
