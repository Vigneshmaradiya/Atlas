//! Low-stock alerts end to end: stock moves -> outbox -> drain -> dispatch -> alert.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_inventory::*;
use atlas_reliability::drain;
use atlas_worker::dispatch;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    user: Uuid,
    warehouse: Uuid,
    product: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    let actor = Actor {
        user_id: user,
        request_id: "setup",
    };
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &actor,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    let wh = atlas_organisation::create_warehouse(
        &mut tx,
        &actor,
        atlas_organisation::NewWarehouse {
            company_id: co.id,
            code: "MAIN".into(),
            name: "Main".into(),
        },
    )
    .await
    .unwrap();
    let unit = atlas_master_data::create_unit(
        &mut tx,
        &actor,
        atlas_master_data::NewUnit {
            code: "KG".into(),
            name: "Kg".into(),
        },
    )
    .await
    .unwrap();
    let p = atlas_master_data::create_product(
        &mut tx,
        &actor,
        atlas_master_data::NewProduct {
            extensions: None,
            sku: "P1".into(),
            name: "P1".into(),
            unit_id: unit.id,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        user,
        warehouse: wh.id,
        product: p.id,
    }
}

async fn stock(pool: &PgPool, w: &W, qty: &str, kind: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.warehouse,
            quantity: d(qty),
            movement_type: kind,
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn level(pool: &PgPool, w: &W, lvl: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    set_reorder_level(
        &mut tx,
        &Actor {
            user_id: w.user,
            request_id: "t",
        },
        SetReorderLevel {
            warehouse_id: w.warehouse,
            product_id: w.product,
            level: d(lvl),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn run(pool: &PgPool) {
    let p = pool.clone();
    drain(pool, 100, 5, move |e| {
        let p = p.clone();
        async move { dispatch(&p, e).await }
    })
    .await
    .unwrap();
}

/// (open, resolved) alerts for the tenant, read through its own tenant transaction.
async fn alerts(pool: &PgPool, w: &W) -> (i64, i64) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let open = sqlx::query_scalar("SELECT count(*) FROM stock_alerts WHERE resolved_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let done =
        sqlx::query_scalar("SELECT count(*) FROM stock_alerts WHERE resolved_at IS NOT NULL")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    (open, done)
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn alert_opens_at_the_level_and_resolves_when_stock_recovers(pool: PgPool) {
    let w = world(&pool, "A").await;
    level(&pool, &w, "10").await;
    stock(&pool, &w, "20", "receipt").await;
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (0, 0), "20 > 10: not low");

    stock(&pool, &w, "-10", "adjustment").await; // exactly at the level counts as low
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (1, 0));

    stock(&pool, &w, "-3", "adjustment").await; // already open: still one
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (1, 0));

    stock(&pool, &w, "10", "receipt").await; // 17 > 10
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (0, 1));
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn crossing_the_level_notifies_storekeepers_once_per_crossing(pool: PgPool) {
    let w = world(&pool, "A").await;
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'keeper') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'reorder_level.write')")
        .bind(w.tenant)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(w.user)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let told = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM notifications WHERE kind = 'low_stock'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    level(&pool, &w, "10").await;
    stock(&pool, &w, "20", "receipt").await;
    run(&pool).await;
    assert_eq!(told().await, 0);
    stock(&pool, &w, "-12", "adjustment").await; // crosses
    run(&pool).await;
    stock(&pool, &w, "-3", "adjustment").await; // still low: no second one
    run(&pool).await;
    assert_eq!(told().await, 1);
    stock(&pool, &w, "20", "receipt").await; // recovers
    run(&pool).await;
    stock(&pool, &w, "-20", "adjustment").await; // crosses again
    run(&pool).await;
    assert_eq!(told().await, 2);
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn the_sweep_finds_every_tenant_as_the_worker_role_without_failing_on_empty_ones(
    pool: PgPool,
) {
    world(&pool, "A").await;
    world(&pool, "B").await;
    assert_eq!(
        atlas_worker::sweep_due(&pool, "2026-03-15".parse().unwrap())
            .await
            .unwrap(),
        0
    );
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn the_same_event_delivered_twice_leaves_one_alert(pool: PgPool) {
    let w = world(&pool, "A").await;
    level(&pool, &w, "10").await;
    stock(&pool, &w, "5", "receipt").await;
    // Deliver every pending event twice, by hand, without marking anything published.
    let events: Vec<(Uuid, Uuid, String, serde_json::Value)> = sqlx::query_as(
        "SELECT id, tenant_id, event_type, payload FROM outbox_events ORDER BY created_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for _ in 0..2 {
        for (id, tenant_id, event_type, payload) in events.clone() {
            dispatch(
                &pool,
                atlas_reliability::Event {
                    id,
                    tenant_id,
                    event_type,
                    aggregate_type: "x".into(),
                    aggregate_id: id,
                    schema_version: 1,
                    payload,
                },
            )
            .await
            .unwrap();
        }
    }
    assert_eq!(alerts(&pool, &w).await, (1, 0));
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn raising_a_level_above_current_stock_raises_the_alert_without_any_movement(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, "50", "receipt").await;
    level(&pool, &w, "10").await;
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (0, 0));
    level(&pool, &w, "100").await;
    run(&pool).await;
    assert_eq!(alerts(&pool, &w).await, (1, 0));
    // The read query agrees with the alert table.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let low = list_low_stock(&mut tx).await.unwrap();
    assert_eq!(
        (low.len(), low[0].quantity, low[0].level),
        (1, d("50"), d("100"))
    );
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn one_tenants_levels_never_alert_another(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    level(&pool, &a, "10").await;
    stock(&pool, &a, "1", "receipt").await;
    level(&pool, &b, "10").await;
    stock(&pool, &b, "500", "receipt").await;
    run(&pool).await;
    assert_eq!(alerts(&pool, &a).await, (1, 0));
    assert_eq!(alerts(&pool, &b).await, (0, 0));
    // B cannot see A's alert, and a recheck for A's pair run under B's tenant finds no level there.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        recheck(&mut tx, a.warehouse, a.product).await.unwrap(),
        Alert::Unchanged
    );
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn unhandled_event_types_are_published_and_bad_payloads_are_retried(pool: PgPool) {
    let w = world(&pool, "A").await;
    for (kind, payload) in [("goods_receipt.posted", "{}"), ("stock.moved", "{}")] {
        sqlx::query("INSERT INTO outbox_events (tenant_id, event_type, aggregate_type, aggregate_id, payload) VALUES ($1, $2, 'x', gen_random_uuid(), $3::jsonb)")
            .bind(w.tenant)
            .bind(kind)
            .bind(payload)
            .execute(&pool)
            .await
            .unwrap();
    }
    run(&pool).await;
    let rows: Vec<(String, i32, bool)> = sqlx::query_as("SELECT event_type, attempts, published_at IS NOT NULL FROM outbox_events WHERE event_type IN ('goods_receipt.posted', 'stock.moved') ORDER BY event_type")
        .fetch_all(&pool)
        .await
        .unwrap();
    // The unhandled one is done without a failed attempt; the malformed one failed once and is not published.
    assert_eq!(
        rows,
        vec![
            ("goods_receipt.posted".into(), 0, true),
            ("stock.moved".into(), 1, false)
        ]
    );
}
