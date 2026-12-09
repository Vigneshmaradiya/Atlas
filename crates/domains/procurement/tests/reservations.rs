mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_inventory::reservations::*;
use atlas_inventory::transfers::{create as transfer, TransferInput, TransferLineInput};
use atlas_inventory::{list_balances, post, BalanceListParams, Posting};
use common::*;
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

async fn stock(pool: &PgPool, w: &W, product: Uuid, wh: Uuid, qty: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: product,
            warehouse_id: wh,
            quantity: d(qty),
            movement_type: "receipt",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn on_hand(c: &mut PgConnection, product: Uuid, wh: Uuid) -> Decimal {
    sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(product)
        .bind(wh)
        .fetch_one(c)
        .await
        .unwrap()
}

fn want(w: &W, qty: &str) -> ReservationInput {
    ReservationInput {
        warehouse_id: w.warehouse,
        product_id: w.p1,
        quantity: d(qty),
        reference: " Job 7 ".into(),
        needed_by: None,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reservations_cannot_over_commit_and_show_in_the_stock_list(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = create(&mut tx, &act(w.user), want(&w, "6")).await.unwrap();
    assert_eq!(
        (a.number.as_str(), a.status.as_str(), a.reference.as_str()),
        ("RS-000001", "active", "Job 7")
    );
    // Only 4 left to reserve.
    let r = create(&mut tx, &act(w.user), want(&w, "5")).await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("only 4")),
        "{r:?}"
    );
    create(&mut tx, &act(w.user), want(&w, "4")).await.unwrap();
    let page = list_balances(&mut tx, &BalanceListParams::default())
        .await
        .unwrap();
    assert_eq!(page.items[0].reserved, d("10"));
    // Nothing in stock to reserve at all.
    let none = create(
        &mut tx,
        &act(w.user),
        ReservationInput {
            product_id: w.p2,
            ..want(&w, "1")
        },
    )
    .await;
    assert!(matches!(none, Err(ApiError::Conflict(_))));
    // Releasing frees the quantity.
    let released = release(&mut tx, &act(w.user), a.id).await.unwrap();
    assert_eq!(released.status, "released");
    create(&mut tx, &act(w.user), want(&w, "6")).await.unwrap();
    assert!(matches!(
        release(&mut tx, &act(w.user), a.id).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn input_is_validated(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for (name, input) in [
        ("zero", want(&w, "0")),
        ("five decimals", want(&w, "1.00001")),
        (
            "no reference",
            ReservationInput {
                reference: "  ".into(),
                ..want(&w, "1")
            },
        ),
        (
            "unknown warehouse",
            ReservationInput {
                warehouse_id: Uuid::new_v4(),
                ..want(&w, "1")
            },
        ),
        (
            "unknown product",
            ReservationInput {
                product_id: Uuid::new_v4(),
                ..want(&w, "1")
            },
        ),
    ] {
        let r = create(&mut tx, &act(w.user), input).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn fulfilling_issues_the_stock_and_closes_the_reservation(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = create(&mut tx, &act(w.user), want(&w, "6")).await.unwrap();
    let f = fulfil(&mut tx, &act(w.user), a.id).await.unwrap();
    assert_eq!(
        (f.status.as_str(), f.closed_by),
        ("fulfilled", Some(w.user))
    );
    assert_eq!(on_hand(&mut tx, w.p1, w.warehouse).await, d("4"));
    let moves: i64 = sqlx::query_scalar("SELECT count(*) FROM stock_movements WHERE source_type = 'stock_reservation' AND source_id = $1 AND movement_type = 'issue' AND quantity = -6")
        .bind(a.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(moves, 1);
    assert!(matches!(
        fulfil(&mut tx, &act(w.user), a.id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        release(&mut tx, &act(w.user), a.id).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_count_may_leave_too_little_and_fulfilling_is_then_refused_whole(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = create(&mut tx, &act(w.user), want(&w, "8")).await.unwrap();
    // The shelf turns out to hold 3: the count is the truth, so the reservation is now short.
    post(
        &mut tx,
        &Posting {
            product_id: w.p1,
            warehouse_id: w.warehouse,
            quantity: d("-7"),
            movement_type: "adjustment",
            source_type: "stock_count",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    let r = fulfil(&mut tx, &act(w.user), a.id).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_transfer_cannot_take_reserved_stock_away(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let other = atlas_organisation::create_warehouse(
        &mut tx,
        &act(w.user),
        atlas_organisation::NewWarehouse {
            company_id: w.company,
            code: "B".into(),
            name: "B".into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create(&mut tx, &act(w.user), want(&w, "6")).await.unwrap();
    let mv = |q: &str| TransferInput {
        from_warehouse_id: w.warehouse,
        to_warehouse_id: other.id,
        notes: None,
        lines: vec![TransferLineInput {
            product_id: w.p1,
            quantity: d(q),
        }],
    };
    let r = transfer(&mut tx, &act(w.user), mv("5")).await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("reserved")),
        "{r:?}"
    );
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create(&mut tx, &act(w.user), want(&w, "6")).await.unwrap();
    transfer(&mut tx, &act(w.user), mv("4")).await.unwrap();
    assert_eq!(on_hand(&mut tx, w.p1, w.warehouse).await, d("6"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_people_reserving_the_last_pieces_one_wins(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "5").await;
    let run = || {
        let (pool, tenant, user, wh, p) = (pool.clone(), w.tenant, w.user, w.warehouse, w.p1);
        tokio::spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = create(
                &mut tx,
                &act(user),
                ReservationInput {
                    warehouse_id: wh,
                    product_id: p,
                    quantity: d("5"),
                    reference: "x".into(),
                    needed_by: None,
                },
            )
            .await
            .map(|_| ());
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        })
    };
    let (a, b) = (run(), run());
    let results = [a.await.unwrap(), b.await.unwrap()];
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn closed_reservations_are_frozen_and_private(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, w.warehouse, "5").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = create(&mut tx, &act(w.user), want(&w, "2")).await.unwrap();
    release(&mut tx, &act(w.user), a.id).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(sqlx::query(
        "UPDATE stock_reservations SET status = 'active', closed_by = NULL WHERE id = $1"
    )
    .bind(a.id)
    .execute(&mut *tx)
    .await
    .is_err());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let b = create(&mut tx, &act(w.user), want(&w, "1")).await.unwrap();
    assert!(
        sqlx::query("UPDATE stock_reservations SET quantity = 2 WHERE id = $1")
            .bind(b.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let other = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(matches!(
        get(&mut tx, a.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        0
    );
}
