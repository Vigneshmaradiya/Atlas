use atlas_administration::glossary::{self, GlossaryInput};
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

fn perms(p: &[&str]) -> HashSet<String> {
    p.iter().map(|s| s.to_string()).collect()
}

fn input(body: &str, base: i32) -> GlossaryInput {
    GlossaryInput {
        body: body.into(),
        note: Some("edit".into()),
        base_version: base,
    }
}

async fn tenant(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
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

#[sqlx::test(migrations = "../../../database/migrations")]
async fn versions_are_append_only_checked_for_conflicts_permissions_and_tenants(pool: PgPool) {
    let (t, u) = tenant(&pool, "A").await;
    let (t2, _) = tenant(&pool, "B").await;
    let a = Actor {
        user_id: u,
        request_id: "t",
    };
    let w = perms(&["glossary.read", "glossary.write"]);
    let r = perms(&["glossary.read"]);
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    // Empty to begin with.
    let cur = glossary::current(&mut tx, &r).await.unwrap();
    assert_eq!((cur.version, cur.body.as_str()), (0, ""));
    // Readers cannot write; nobody without read can read.
    assert!(matches!(
        glossary::save(&mut tx, &a, &r, input("x", 0)).await,
        Err(ApiError::Forbidden)
    ));
    assert!(matches!(
        glossary::current(&mut tx, &perms(&[])).await,
        Err(ApiError::Forbidden)
    ));
    let v1 = glossary::save(
        &mut tx,
        &a,
        &w,
        input("# Terms\n\nMargin: sales less cost.", 0),
    )
    .await
    .unwrap();
    assert_eq!(v1.version, 1);
    let v2 = glossary::save(
        &mut tx,
        &a,
        &w,
        input("# Terms\n\nMargin: price less cost.", 1),
    )
    .await
    .unwrap();
    assert_eq!(v2.version, 2);
    // Old versions stay readable; a stale base, or no change, is refused.
    assert!(glossary::version(&mut tx, &r, 1)
        .await
        .unwrap()
        .body
        .contains("sales less cost"));
    assert!(matches!(
        glossary::save(&mut tx, &a, &w, input("other", 1)).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        glossary::save(
            &mut tx,
            &a,
            &w,
            input("# Terms\n\nMargin: price less cost.", 2)
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        glossary::save(&mut tx, &a, &w, input(&"x".repeat(20_001), 2)).await,
        Err(ApiError::Validation(_))
    ));
    assert_eq!(glossary::history(&mut tx, &r).await.unwrap().len(), 2);
    assert_eq!(glossary::current_body(&mut tx).await.unwrap(), v2.body);
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'glossary.save'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(n, 2);
    // Append-only: the application role cannot rewrite or delete a version.
    assert!(sqlx::query("UPDATE glossary_versions SET body = 'x'")
        .execute(&mut *tx)
        .await
        .is_err());
    drop(tx);
    // Another organisation sees nothing.
    let mut tx = begin_tenant(&pool, t2).await.unwrap();
    assert_eq!(glossary::current(&mut tx, &r).await.unwrap().version, 0);
    assert_eq!(glossary::current_body(&mut tx).await.unwrap(), "");
}
