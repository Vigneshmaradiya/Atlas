use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_inventory::reservations::reserved;
use atlas_inventory::{post, Posting};
use atlas_manufacturing::*;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    user: Uuid,
    main: Uuid,
    fg: Uuid,
    fin: Uuid,
    c1: Uuid,
    c2: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}
fn act(w: &W) -> Actor<'static> {
    Actor {
        user_id: w.user,
        request_id: "t",
    }
}

/// A tenant with a company, two warehouses (MAIN for components, FG for finished goods) and products FIN, C1, C2.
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
    let a = Actor {
        user_id: user,
        request_id: "setup",
    };
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    let mut whs = Vec::new();
    for code in ["MAIN", "FG"] {
        whs.push(
            atlas_organisation::create_warehouse(
                &mut tx,
                &a,
                atlas_organisation::NewWarehouse {
                    company_id: co.id,
                    code: code.into(),
                    name: code.into(),
                },
            )
            .await
            .unwrap()
            .id,
        );
    }
    let unit = atlas_master_data::create_unit(
        &mut tx,
        &a,
        atlas_master_data::NewUnit {
            code: "EA".into(),
            name: "Each".into(),
        },
    )
    .await
    .unwrap();
    let mut ps = Vec::new();
    for sku in ["FIN", "C1", "C2"] {
        ps.push(
            atlas_master_data::create_product(
                &mut tx,
                &a,
                atlas_master_data::NewProduct {
                    extensions: None,
                    sku: sku.into(),
                    name: sku.into(),
                    unit_id: unit.id,
                },
            )
            .await
            .unwrap()
            .id,
        );
    }
    tx.commit().await.unwrap();
    W {
        tenant,
        user,
        main: whs[0],
        fg: whs[1],
        fin: ps[0],
        c1: ps[1],
        c2: ps[2],
    }
}

async fn stock(pool: &PgPool, w: &W, product: Uuid, qty: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: product,
            warehouse_id: w.main,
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

async fn on_hand(pool: &PgPool, w: &W, product: Uuid, wh: Uuid) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(product)
        .bind(wh)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

async fn res(pool: &PgPool, w: &W, product: Uuid) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    reserved(&mut tx, product, w.main).await.unwrap()
}

/// FIN = 2 x C1 + 1 x C2 with 10% scrap.
async fn bom(pool: &PgPool, w: &W) -> Bom {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let b = create_bom(
        &mut tx,
        &act(w),
        BomInput {
            product_id: w.fin,
            note: None,
            lines: vec![
                BomLineInput {
                    component_product_id: w.c1,
                    quantity_per: d("2"),
                    scrap_percent: None,
                },
                BomLineInput {
                    component_product_id: w.c2,
                    quantity_per: d("1"),
                    scrap_percent: Some(d("10")),
                },
            ],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    b
}

async fn order(pool: &PgPool, w: &W, qty: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let o = create_order(
        &mut tx,
        &act(w),
        ProductionOrderInput {
            product_id: w.fin,
            bom_id: None,
            warehouse_id: w.main,
            quantity: d(qty),
            due_date: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    o.order.id
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn boms_are_versioned_and_validated(pool: PgPool) {
    let w = world(&pool, "A").await;
    let v1 = bom(&pool, &w).await;
    let v2 = bom(&pool, &w).await;
    assert_eq!((v1.header.version, v2.header.version), (1, 2));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let list = list_boms(&mut tx, &BomFilter::default()).await.unwrap();
    assert_eq!(
        list.iter()
            .map(|h| (h.version, h.current))
            .collect::<Vec<_>>(),
        vec![(2, true), (1, false)]
    );
    assert_eq!(v1.lines.len(), 2);
    assert_eq!(v1.lines[1].scrap_percent, d("10"));
    let line = |c, q: &str| BomLineInput {
        component_product_id: c,
        quantity_per: d(q),
        scrap_percent: None,
    };
    for (name, lines) in [
        ("none", vec![]),
        ("self", vec![line(w.fin, "1")]),
        ("zero", vec![line(w.c1, "0")]),
        ("five decimals", vec![line(w.c1, "1.00001")]),
        ("duplicate", vec![line(w.c1, "1"), line(w.c1, "2")]),
        (
            "scrap 100",
            vec![BomLineInput {
                scrap_percent: Some(d("100")),
                ..line(w.c1, "1")
            }],
        ),
    ] {
        let r = create_bom(
            &mut tx,
            &act(&w),
            BomInput {
                product_id: w.fin,
                note: None,
                lines,
            },
        )
        .await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_order_with_missing_components_tells_its_creator_once(pool: PgPool) {
    let w = world(&pool, "A").await;
    bom(&pool, &w).await;
    stock(&pool, &w, w.c1, "25").await;
    stock(&pool, &w, w.c2, "10").await; // needs 11
    order(&pool, &w, "10").await;
    order(&pool, &w, "1").await; // fully covered by stock: says nothing
    let got: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, body FROM notifications WHERE user_id = $1")
            .bind(w.user)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        got,
        [(
            "production_shortage".to_string(),
            "Short of C2.".to_string()
        )]
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn release_reserves_components_and_refuses_on_shortage(pool: PgPool) {
    let w = world(&pool, "A").await;
    bom(&pool, &w).await;
    stock(&pool, &w, w.c1, "25").await;
    stock(&pool, &w, w.c2, "10").await; // needs 11
    let id = order(&pool, &w, "10").await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rows = shortages(&mut tx, &ShortageParams::default())
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].sku.as_str(), rows[0].shortage), ("C2", d("1")));
    let r = release_order(&mut tx, &act(&w), id).await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("C2")),
        "{r:?}"
    );
    drop(tx); // rolled back: C1 was reserved first, but nothing may remain
    assert_eq!(res(&pool, &w, w.c1).await, d("0"));

    stock(&pool, &w, w.c2, "2").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = release_order(&mut tx, &act(&w), id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(o.order.status, "released");
    assert_eq!(o.components[0].required, d("20"));
    assert_eq!(o.components[1].required, d("11"));
    assert_eq!(res(&pool, &w, w.c1).await, d("20"));
    assert_eq!(res(&pool, &w, w.c2).await, d("11"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(shortages(&mut tx, &ShortageParams::default())
        .await
        .unwrap()
        .is_empty());
    // Released twice, and a cancelled order frees its reservations.
    assert!(matches!(
        release_order(&mut tx, &act(&w), id).await,
        Err(ApiError::Conflict(_))
    ));
    cancel_order(&mut tx, &act(&w), id).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(res(&pool, &w, w.c1).await, d("0"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn partial_completions_move_stock_exactly_and_reversal_restores_it(pool: PgPool) {
    let w = world(&pool, "A").await;
    bom(&pool, &w).await;
    stock(&pool, &w, w.c1, "25").await;
    stock(&pool, &w, w.c2, "12").await;
    let id = order(&pool, &w, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    release_order(&mut tx, &act(&w), id).await.unwrap();
    tx.commit().await.unwrap();

    let done = |q: &str| CompleteInput {
        quantity: d(q),
        receipt_warehouse_id: w.fg,
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = complete_order(&mut tx, &act(&w), id, done("4"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (o.order.status.as_str(), o.order.quantity_produced),
        ("in_progress", d("4"))
    );
    // 4 x 2 = 8 of C1; 4 x 1.1 = 4.4 of C2.
    assert_eq!(on_hand(&pool, &w, w.c1, w.main).await, d("17"));
    assert_eq!(on_hand(&pool, &w, w.c2, w.main).await, d("7.6"));
    assert_eq!(on_hand(&pool, &w, w.fin, w.fg).await, d("4"));
    // The rest is reserved again.
    assert_eq!(res(&pool, &w, w.c1).await, d("12"));
    assert_eq!(res(&pool, &w, w.c2).await, d("6.6"));

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let over = complete_order(&mut tx, &act(&w), id, done("6.0001")).await;
    assert!(matches!(over, Err(ApiError::Conflict(_))), "{over:?}");
    drop(tx);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = complete_order(&mut tx, &act(&w), id, done("6"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(o.order.status, "completed");
    assert_eq!(on_hand(&pool, &w, w.c1, w.main).await, d("5"));
    assert_eq!(on_hand(&pool, &w, w.c2, w.main).await, d("1"));
    assert_eq!(on_hand(&pool, &w, w.fin, w.fg).await, d("10"));
    assert_eq!(res(&pool, &w, w.c1).await, d("0"));
    let sum: Decimal = {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        sqlx::query_scalar("SELECT sum(quantity) FROM stock_movements WHERE source_type = 'production_completion' AND product_id = $1")
            .bind(w.c2)
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(sum, d("-11")); // the parts add up to the whole

    // Reverse the first completion: opposite movements, nothing deleted.
    let first = o.completions[0].id;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = reverse_completion(&mut tx, &act(&w), id, first, Some("test".into()))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (o.order.status.as_str(), o.order.quantity_produced),
        ("in_progress", d("6"))
    );
    assert!(o.completions[0].reversed_at.is_some());
    assert_eq!(on_hand(&pool, &w, w.c1, w.main).await, d("13"));
    assert_eq!(on_hand(&pool, &w, w.c2, w.main).await, d("5.4"));
    assert_eq!(on_hand(&pool, &w, w.fin, w.fg).await, d("6"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let again = reverse_completion(&mut tx, &act(&w), id, first, None).await;
    assert!(matches!(again, Err(ApiError::Conflict(_))), "{again:?}");
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM stock_movements WHERE movement_type = 'reversal'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(n, 3);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn completion_is_all_or_nothing_and_reversal_needs_the_finished_goods(pool: PgPool) {
    let w = world(&pool, "A").await;
    bom(&pool, &w).await;
    stock(&pool, &w, w.c1, "25").await;
    stock(&pool, &w, w.c2, "12").await;
    let id = order(&pool, &w, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    release_order(&mut tx, &act(&w), id).await.unwrap();
    tx.commit().await.unwrap();
    // Stock vanishes by a count-like adjustment (reservation does not stop an adjustment); completion must refuse.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.c2,
            warehouse_id: w.main,
            quantity: d("-12"),
            movement_type: "adjustment",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = complete_order(
        &mut tx,
        &act(&w),
        id,
        CompleteInput {
            quantity: d("1"),
            receipt_warehouse_id: w.fg,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    drop(tx);
    assert_eq!(on_hand(&pool, &w, w.c1, w.main).await, d("25"));
    assert_eq!(on_hand(&pool, &w, w.fin, w.fg).await, d("0"));

    // Finished goods used elsewhere: reversal is refused and nothing changes.
    stock(&pool, &w, w.c2, "12").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = complete_order(
        &mut tx,
        &act(&w),
        id,
        CompleteInput {
            quantity: d("2"),
            receipt_warehouse_id: w.fg,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.fin,
            warehouse_id: w.fg,
            quantity: d("-1"),
            movement_type: "issue",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = reverse_completion(&mut tx, &act(&w), id, o.completions[0].id, None).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_or_use_each_others_manufacturing_data(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let v = bom(&pool, &a).await;
    stock(&pool, &a, a.c1, "25").await;
    stock(&pool, &a, a.c2, "12").await;
    let id = order(&pool, &a, "1").await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list_boms(&mut tx, &BomFilter::default())
        .await
        .unwrap()
        .is_empty());
    assert!(matches!(
        get_bom(&mut tx, v.header.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        order_detail(&mut tx, id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        release_order(&mut tx, &act(&b), id).await,
        Err(ApiError::NotFound(_))
    ));
    assert_eq!(
        list_orders(&mut tx, &ProductionOrderListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    // Another tenant's product cannot be used.
    let r = create_order(
        &mut tx,
        &act(&b),
        ProductionOrderInput {
            product_id: a.fin,
            bom_id: None,
            warehouse_id: b.main,
            quantity: d("1"),
            due_date: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
}
