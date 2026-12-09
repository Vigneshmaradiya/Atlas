use atlas_administration::saved_views::*;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn tenant_user(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    (t, user(pool, t, &format!("{name}-u1")).await)
}

async fn user(pool: &PgPool, t: Uuid, sub: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(t)
    .bind(sub)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn act(u: Uuid) -> Actor<'static> {
    Actor {
        user_id: u,
        request_id: "t",
    }
}

fn input(key: &str, name: &str, state: serde_json::Value) -> SavedViewInput {
    SavedViewInput {
        grid_key: key.into(),
        name: name.into(),
        state,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn save_upserts_lists_own_views_and_audits(pool: PgPool) {
    let (t, u1) = tenant_user(&pool, "A").await;
    let u2 = user(&pool, t, "u2").await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let v = save(
        &mut tx,
        &act(u1),
        input("stock", " Mine ", json!({"hidden": ["a"]})),
    )
    .await
    .unwrap();
    assert_eq!(v.name, "Mine");
    // Same name again replaces the state rather than adding a row or failing.
    let v2 = save(
        &mut tx,
        &act(u1),
        input("stock", "Mine", json!({"hidden": ["b"]})),
    )
    .await
    .unwrap();
    assert_eq!(v2.id, v.id);
    save(&mut tx, &act(u1), input("other", "Mine", json!({})))
        .await
        .unwrap();
    save(&mut tx, &act(u2), input("stock", "Theirs", json!({})))
        .await
        .unwrap();

    let mine = list(&mut tx, u1, "stock").await.unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].state, json!({"hidden": ["b"]}));
    assert_eq!(list(&mut tx, u2, "stock").await.unwrap().len(), 1);

    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'saved_view.save' AND actor_user_id = $1",
    )
    .bind(u1)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audits, 3);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn delete_is_own_only_and_bad_input_is_refused(pool: PgPool) {
    let (t, u1) = tenant_user(&pool, "A").await;
    let u2 = user(&pool, t, "u2").await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let v = save(&mut tx, &act(u1), input("stock", "Mine", json!({})))
        .await
        .unwrap();
    assert!(matches!(
        delete(&mut tx, &act(u2), v.id).await,
        Err(ApiError::NotFound(_))
    ));
    delete(&mut tx, &act(u1), v.id).await.unwrap();
    assert!(list(&mut tx, u1, "stock").await.unwrap().is_empty());

    let big = json!({"x": "y".repeat(4000)});
    for bad in [
        input("Bad Key", "n", json!({})),
        input("stock", "  ", json!({})),
        input("stock", &"n".repeat(61), json!({})),
        input("stock", "n", json!([1])),
        input("stock", "n", big),
    ] {
        assert!(matches!(
            save(&mut tx, &act(u1), bad).await,
            Err(ApiError::Validation(_))
        ));
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_views(pool: PgPool) {
    let (ta, ua) = tenant_user(&pool, "A").await;
    let (tb, _) = tenant_user(&pool, "B").await;
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    save(&mut tx, &act(ua), input("stock", "Mine", json!({})))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM saved_views")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
}
