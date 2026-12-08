mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_inventory::transfers::*;
use atlas_inventory::{post, Posting};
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

fn move_of(w: &W, from: Uuid, to: Uuid, lines: Vec<(Uuid, &str)>) -> TransferInput {
    let _ = w;
    TransferInput {
        from_warehouse_id: from,
        to_warehouse_id: to,
        notes: Some(" move ".into()),
        lines: lines
            .into_iter()
            .map(|(p, q)| TransferLineInput {
                product_id: p,
                quantity: d(q),
            })
            .collect(),
    }
}

async fn warehouse(pool: &PgPool, w: &W, company: Uuid, code: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let wh = atlas_organisation::create_warehouse(
        &mut tx,
        &act(w.user),
        atlas_organisation::NewWarehouse {
            company_id: company,
            code: code.into(),
            name: code.into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    wh.id
}

/// Puts `qty` of `product` into `wh` through the real ledger.
async fn stock(pool: &PgPool, w: &W, product: Uuid, wh: Uuid, qty: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: product,
            warehouse_id: wh,
            quantity: d(qty),
            movement_type: "adjustment",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn qty(c: &mut PgConnection, product: Uuid, wh: Uuid) -> Decimal {
    sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(product)
        .bind(wh)
        .fetch_one(c)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_transfer_moves_stock_and_leaves_a_ledger_trail(pool: PgPool) {
    let w = world(&pool, "A").await;
    let b = warehouse(&pool, &w, w.company, "B").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let t = create(
        &mut tx,
        &act(w.user),
        move_of(&w, w.warehouse, b, vec![(w.p1, "4")]),
    )
    .await
    .unwrap();
    assert_eq!(
        (t.header.number.as_str(), t.header.notes.as_deref()),
        ("ST-000001", Some("move"))
    );
    assert_eq!(
        (
            qty(&mut tx, w.p1, w.warehouse).await,
            qty(&mut tx, w.p1, b).await
        ),
        (d("6"), d("4"))
    );
    let moves: i64 = sqlx::query_scalar("SELECT count(*) FROM stock_movements WHERE source_type = 'stock_transfer' AND source_id = $1 AND movement_type = 'transfer'")
        .bind(t.header.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(moves, 2);
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'stock_transfer.created' AND entity_id = $1")
        .bind(t.header.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        1
    );
    // A correction is a transfer back.
    let back = create(
        &mut tx,
        &act(w.user),
        move_of(&w, b, w.warehouse, vec![(w.p1, "4")]),
    )
    .await
    .unwrap();
    assert_eq!(back.header.number, "ST-000002");
    assert_eq!(qty(&mut tx, w.p1, w.warehouse).await, d("10"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_transfer_without_enough_stock_posts_nothing(pool: PgPool) {
    let w = world(&pool, "A").await;
    let b = warehouse(&pool, &w, w.company, "B").await;
    stock(&pool, &w, w.p1, w.warehouse, "10").await;
    stock(&pool, &w, w.p2, w.warehouse, "1").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // The first line fits, the second does not: the whole transfer is refused.
    let r = create(
        &mut tx,
        &act(w.user),
        move_of(&w, w.warehouse, b, vec![(w.p1, "4"), (w.p2, "2")]),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        (
            qty(&mut tx, w.p1, w.warehouse).await,
            qty(&mut tx, w.p1, b).await
        ),
        (d("10"), d("0"))
    );
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        0
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn bad_input_and_other_companies_are_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let b = warehouse(&pool, &w, w.company, "B").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let other_co = atlas_organisation::create_company(
        &mut tx,
        &act(w.user),
        atlas_organisation::NewCompany {
            name: "Other".into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let elsewhere = warehouse(&pool, &w, other_co.id, "X").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for (name, input) in [
        (
            "same warehouse",
            move_of(&w, w.warehouse, w.warehouse, vec![(w.p1, "1")]),
        ),
        ("no lines", move_of(&w, w.warehouse, b, vec![])),
        (
            "duplicate product",
            move_of(&w, w.warehouse, b, vec![(w.p1, "1"), (w.p1, "2")]),
        ),
        ("zero", move_of(&w, w.warehouse, b, vec![(w.p1, "0")])),
        (
            "five decimals",
            move_of(&w, w.warehouse, b, vec![(w.p1, "1.00001")]),
        ),
        (
            "other company",
            move_of(&w, w.warehouse, elsewhere, vec![(w.p1, "1")]),
        ),
        (
            "unknown warehouse",
            move_of(&w, w.warehouse, Uuid::new_v4(), vec![(w.p1, "1")]),
        ),
        (
            "unknown product",
            move_of(&w, w.warehouse, b, vec![(Uuid::new_v4(), "1")]),
        ),
    ] {
        let r = create(&mut tx, &act(w.user), input).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_posted_transfer_cannot_be_edited_and_other_tenants_cannot_see_it(pool: PgPool) {
    let w = world(&pool, "A").await;
    let b = warehouse(&pool, &w, w.company, "B").await;
    stock(&pool, &w, w.p1, w.warehouse, "5").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let t = create(
        &mut tx,
        &act(w.user),
        move_of(&w, w.warehouse, b, vec![(w.p1, "1")]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE stock_transfers SET notes = 'x' WHERE id = $1")
            .bind(t.header.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        sqlx::query("DELETE FROM stock_transfer_lines WHERE transfer_id = $1")
            .bind(t.header.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let other = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(matches!(
        get(&mut tx, t.header.id).await,
        Err(ApiError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn opposite_transfers_at_the_same_time_do_not_deadlock(pool: PgPool) {
    let w = world(&pool, "A").await;
    let b = warehouse(&pool, &w, w.company, "B").await;
    for p in [w.p1, w.p2] {
        stock(&pool, &w, p, w.warehouse, "100").await;
        stock(&pool, &w, p, b, "100").await;
    }
    let mut handles = vec![];
    for i in 0..8 {
        let (pool, tenant, user, a, bb, p1, p2) =
            (pool.clone(), w.tenant, w.user, w.warehouse, b, w.p1, w.p2);
        handles.push(tokio::spawn(async move {
            let (from, to) = if i % 2 == 0 { (a, bb) } else { (bb, a) };
            // Lines listed in opposite orders on purpose: the code, not the caller, picks the lock order.
            let lines = if i % 2 == 0 {
                vec![(p1, "1"), (p2, "1")]
            } else {
                vec![(p2, "1"), (p1, "1")]
            };
            let input = TransferInput {
                from_warehouse_id: from,
                to_warehouse_id: to,
                notes: None,
                lines: lines
                    .into_iter()
                    .map(|(p, q)| TransferLineInput {
                        product_id: p,
                        quantity: d(q),
                    })
                    .collect(),
            };
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = create(&mut tx, &act(user), input).await.map(|_| ());
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        }));
    }
    for h in handles {
        h.await.unwrap().unwrap();
    }
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Four each way: nothing was created or lost.
    assert_eq!(
        qty(&mut tx, w.p1, w.warehouse).await + qty(&mut tx, w.p1, b).await,
        d("200")
    );
}
