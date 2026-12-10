use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_notifications::*;
use sqlx::PgPool;
use uuid::Uuid;

async fn tenant(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn user(pool: &PgPool, tenant: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A role holding exactly `code`, given to `user`.
async fn grant(pool: &PgPool, tenant: Uuid, user: Uuid, code: &str) {
    let role: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(tenant)
            .bind(format!("r-{}", Uuid::new_v4()))
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
    )
    .bind(tenant)
    .bind(role)
    .bind(code)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(tenant)
        .bind(user)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
}

fn note(source: Uuid, key: Option<&str>) -> Note<'_> {
    Note {
        kind: "approval_requested",
        title: "Purchase order PO-1 needs your decision",
        body: "",
        link: "/purchase-orders/x",
        source_type: "purchase_order",
        source_id: source,
        dedupe_key: key,
    }
}

async fn count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_notification_commits_and_rolls_back_with_its_transaction(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let u = user(&pool, t, "u").await;

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    notify(&mut tx, u, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(count(&pool).await, 0);

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    notify(&mut tx, u, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&pool).await, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn users_see_and_mark_only_their_own(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let (a, b) = (user(&pool, t, "a").await, user(&pool, t, "b").await);
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    notify(&mut tx, a, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    notify(&mut tx, b, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    notify(&mut tx, b, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    let mine = list(&mut tx, a, &ListParams::default()).await.unwrap();
    assert_eq!((mine.items.len(), mine.unread), (1, 1));
    let theirs = list(&mut tx, b, &ListParams::default()).await.unwrap();
    assert_eq!((theirs.items.len(), theirs.unread), (2, 2));

    // A cannot mark B's notification: it looks like it does not exist, and stays unread.
    let b_id = theirs.items[0].id;
    assert!(matches!(
        mark_read(&mut tx, a, b_id).await,
        Err(ApiError::NotFound(_))
    ));
    assert_eq!(unread_count(&mut tx, b).await.unwrap(), 2);

    mark_read(&mut tx, b, b_id).await.unwrap();
    assert_eq!(unread_count(&mut tx, b).await.unwrap(), 1);
    // "Mark all" is also limited to the caller.
    assert_eq!(mark_all_read(&mut tx, b).await.unwrap(), 1);
    assert_eq!(unread_count(&mut tx, a).await.unwrap(), 1);
    let only_unread = ListParams {
        unread: Some(true),
        ..Default::default()
    };
    assert_eq!(list(&mut tx, b, &only_unread).await.unwrap().items.len(), 0);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_are_isolated(pool: PgPool) {
    let (t1, t2) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    let u1 = user(&pool, t1, "u1").await;
    let mut tx = begin_tenant(&pool, t1).await.unwrap();
    notify(&mut tx, u1, &note(Uuid::new_v4(), None))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Another organisation's transaction cannot see the row, even by asking for the user's id.
    let mut other = begin_tenant(&pool, t2).await.unwrap();
    assert_eq!(
        list(&mut other, u1, &ListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    // And cannot write a row into the first organisation.
    let r = sqlx::query("INSERT INTO notifications (tenant_id, user_id, kind, title) VALUES ($1, $2, 'low_stock', 'x')")
        .bind(t1)
        .bind(u1)
        .execute(&mut *other)
        .await;
    assert!(r.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn holders_are_found_by_permission_code_and_a_dedupe_key_stores_once(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let (a, b, c) = (
        user(&pool, t, "a").await,
        user(&pool, t, "b").await,
        user(&pool, t, "c").await,
    );
    grant(&pool, t, a, "purchase_order.approve").await;
    grant(&pool, t, b, "purchase_order.approve").await;
    grant(&pool, t, c, "purchase_order.read").await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let sent = notify_holders(
        &mut tx,
        "purchase_order.approve",
        None,
        &[a],
        &note(Uuid::new_v4(), None),
    )
    .await
    .unwrap();
    assert_eq!(sent, 1);
    assert_eq!(unread_count(&mut tx, b).await.unwrap(), 1);
    assert_eq!(
        unread_count(&mut tx, a).await.unwrap() + unread_count(&mut tx, c).await.unwrap(),
        0
    );

    let src = Uuid::new_v4();
    assert!(notify(&mut tx, a, &note(src, Some("k"))).await.unwrap());
    assert!(!notify(&mut tx, a, &note(src, Some("k"))).await.unwrap());
    assert_eq!(unread_count(&mut tx, a).await.unwrap(), 1);
}
