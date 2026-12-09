mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_inventory::reports::{ledger, overview, LedgerParams};
use atlas_inventory::reservations::{create as reserve, ReservationInput};
use atlas_inventory::{post, set_reorder_level, Posting, SetReorderLevel};
use chrono::{Duration, Utc};
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

async fn mv(pool: &PgPool, w: &W, qty: &str, kind: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.p1,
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

fn params(w: &W) -> LedgerParams {
    LedgerParams {
        product_id: w.p1,
        warehouse_id: None,
        from: None,
        to: None,
        movement_type: None,
        limit: None,
        offset: None,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn ledger_runs_a_balance_and_filters_keep_it_true(pool: PgPool) {
    let w = world(&pool, "A").await;
    mv(&pool, &w, "10", "receipt").await;
    mv(&pool, &w, "-3", "adjustment").await;
    mv(&pool, &w, "5", "receipt").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();

    let all = ledger(&mut tx, &params(&w)).await.unwrap();
    let balances: Vec<_> = all.items.iter().map(|r| r.balance).collect();
    assert_eq!(balances, [d("10"), d("7"), d("12")]);
    assert_eq!(all.opening_balance, d("0"));

    // A type filter hides rows but the balance column still counts the hidden ones.
    let receipts = ledger(
        &mut tx,
        &LedgerParams {
            movement_type: Some("receipt".into()),
            ..params(&w)
        },
    )
    .await
    .unwrap();
    assert_eq!(receipts.total, 2);
    assert_eq!(receipts.items[1].balance, d("12"));

    // Paging: second page of one row.
    let page = ledger(
        &mut tx,
        &LedgerParams {
            limit: Some(1),
            offset: Some(1),
            ..params(&w)
        },
    )
    .await
    .unwrap();
    assert_eq!((page.total, page.items[0].balance), (3, d("7")));

    // From tomorrow: nothing in range, opening balance is everything before.
    let tomorrow = (Utc::now() + Duration::days(1)).date_naive();
    let none = ledger(
        &mut tx,
        &LedgerParams {
            from: Some(tomorrow),
            ..params(&w)
        },
    )
    .await
    .unwrap();
    assert_eq!((none.total, none.opening_balance), (0, d("12")));
    // Today covers all three; an inverted range is refused.
    let today = Utc::now().date_naive();
    let day = ledger(
        &mut tx,
        &LedgerParams {
            from: Some(today),
            to: Some(today),
            ..params(&w)
        },
    )
    .await
    .unwrap();
    assert_eq!(day.total, 3);
    let bad = ledger(
        &mut tx,
        &LedgerParams {
            from: Some(tomorrow),
            to: Some(today),
            ..params(&w)
        },
    )
    .await;
    assert!(bad.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn overview_sums_reserved_available_and_low_stock_and_is_tenant_scoped(pool: PgPool) {
    let w = world(&pool, "A").await;
    let other = world(&pool, "B").await;
    mv(&pool, &w, "10", "receipt").await;
    mv(&pool, &other, "99", "receipt").await;
    let actor = Actor {
        user_id: w.user,
        request_id: "t",
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    reserve(
        &mut tx,
        &actor,
        ReservationInput {
            warehouse_id: w.warehouse,
            product_id: w.p1,
            quantity: d("4"),
            reference: "Job".into(),
            needed_by: None,
        },
    )
    .await
    .unwrap();
    for (product, level) in [(w.p1, "10"), (w.p2, "0")] {
        set_reorder_level(
            &mut tx,
            &actor,
            SetReorderLevel {
                warehouse_id: w.warehouse,
                product_id: product,
                level: d(level),
            },
        )
        .await
        .unwrap();
    }
    let rows = overview(&mut tx).await.unwrap();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(
        (
            r.products,
            r.on_hand,
            r.reserved,
            r.available,
            r.below_reorder
        ),
        (1, d("10"), d("4"), d("6"), 2)
    );
}
