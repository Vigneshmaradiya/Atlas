mod common;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::*;
use common::*;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "../../../database/migrations")]
async fn create_numbers_totals_and_audit(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // 3 x 0.3333 = 0.9999 -> 1.00 ; 12.5 x 99.95 = 1249.375 -> 1249.38 (half away from zero)
    let po = create(
        &mut tx,
        &actor(&w),
        input(
            &w,
            vec![line(w.p1, "3", "0.3333"), line(w.p2, "12.5", "99.95")],
        ),
    )
    .await
    .unwrap();
    assert_eq!(
        (
            po.header.number.as_str(),
            po.header.status.as_str(),
            po.header.currency.as_str()
        ),
        ("PO-000001", "draft", "INR")
    );
    assert_eq!(po.lines[0].line_total, d("1.00"));
    assert_eq!(po.lines[1].line_total, d("1249.38"));
    assert_eq!(po.total, d("1250.38"));
    assert_eq!(
        (
            po.lines[0].line_no,
            po.lines[1].line_no,
            po.lines[0].unit_code.as_str()
        ),
        (1, 2, "KG")
    );
    assert_eq!(po.lines[0].received_quantity, Decimal::ZERO);
    let second = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "1")]))
        .await
        .unwrap();
    assert_eq!(second.header.number, "PO-000002");
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'purchase_order.created'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 2);
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        2
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn numbers_are_unique_under_concurrency_and_per_tenant(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let mut tasks = vec![];
    for _ in 0..8 {
        let (pool, tenant, company) = (pool.clone(), a.tenant, a.company);
        tasks.push(tokio::spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let n = next_number(&mut tx, company, "purchase_order", "PO")
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(20)).await; // hold the lock
            tx.commit().await.unwrap();
            n
        }));
    }
    let mut got = vec![];
    for t in tasks {
        got.push(t.await.unwrap());
    }
    got.sort();
    let want: Vec<String> = (1..=8).map(|i| format!("PO-{i:06}")).collect();
    assert_eq!(got, want, "no duplicates and no gaps");

    // Tenant B has its own counter, and a rolled-back allocation hands its number back.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        next_number(&mut tx, b.company, "purchase_order", "PO")
            .await
            .unwrap(),
        "PO-000001"
    );
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        next_number(&mut tx, b.company, "purchase_order", "PO")
            .await
            .unwrap(),
        "PO-000001"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn invalid_input_is_rejected(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    let cases: Vec<(&str, PurchaseOrderInput)> = vec![
        ("no lines", input(&w, vec![])),
        ("zero qty", input(&w, vec![line(w.p1, "0", "1")])),
        ("negative price", input(&w, vec![line(w.p1, "1", "-1")])),
        ("5 decimals", input(&w, vec![line(w.p1, "1.00001", "1")])),
        (
            "duplicate product",
            input(&w, vec![line(w.p1, "1", "1"), line(w.p1, "2", "1")]),
        ),
        (
            "unknown product",
            input(&w, vec![line(Uuid::new_v4(), "1", "1")]),
        ),
        (
            "bad currency",
            PurchaseOrderInput {
                order_date: None,
                exchange_rate: None,
                currency: Some("rupee".into()),
                ..input(&w, vec![line(w.p1, "1", "1")])
            },
        ),
        (
            "unknown supplier",
            PurchaseOrderInput {
                order_date: None,
                exchange_rate: None,
                supplier_id: Uuid::new_v4(),
                ..input(&w, vec![line(w.p1, "1", "1")])
            },
        ),
        (
            "unknown warehouse",
            PurchaseOrderInput {
                order_date: None,
                exchange_rate: None,
                warehouse_id: Uuid::new_v4(),
                ..input(&w, vec![line(w.p1, "1", "1")])
            },
        ),
    ];
    for (name, case) in cases {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let r = create(&mut tx, &a, case).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
    }
    // A trailing-zero price is fine (1.5000 is 1.5), and inactive references are refused.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        create(&mut tx, &a, input(&w, vec![line(w.p1, "1.5000", "2.0000")]))
            .await
            .is_ok()
    );
    sqlx::query("UPDATE suppliers SET active = false")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(matches!(
        create(&mut tx, &a, input(&w, vec![line(w.p1, "1", "1")])).await,
        Err(ApiError::Validation(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn lifecycle_and_frozen_lines(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let po = create(&mut tx, &a, input(&w, vec![line(w.p1, "10", "5")]))
        .await
        .unwrap();
    let id = po.header.id;

    // Draft: content can be replaced.
    let edited = update_draft(
        &mut tx,
        &a,
        id,
        PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            notes: Some(" rush ".into()),
            ..input(&w, vec![line(w.p2, "2", "7.5")])
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            edited.lines.len(),
            edited.total,
            edited.header.notes.as_deref()
        ),
        (1, d("15.00"), Some("rush"))
    );

    let approved = approve(&mut tx, &approver(&w), id).await.unwrap();
    assert_eq!(approved.header.status, "approved");
    assert!(matches!(
        approve(&mut tx, &approver(&w), id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        update_draft(&mut tx, &a, id, input(&w, vec![line(w.p1, "1", "1")])).await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();

    // The database itself refuses: edits/deletes of frozen lines, over-receipt, illegal status moves.
    let q = |sql: &'static str| {
        let pool = pool.clone();
        async move { sqlx::query(sql).execute(&pool).await }
    };
    assert!(
        q("UPDATE purchase_order_lines SET quantity = 999")
            .await
            .is_err(),
        "frozen quantity"
    );
    assert!(
        q("UPDATE purchase_order_lines SET unit_price = 0")
            .await
            .is_err(),
        "frozen price"
    );
    assert!(
        q("DELETE FROM purchase_order_lines").await.is_err(),
        "frozen delete"
    );
    assert!(
        q("UPDATE purchase_order_lines SET received_quantity = 2.0001")
            .await
            .is_err(),
        "over-receipt (quantity is 2)"
    );
    assert!(
        q("UPDATE purchase_order_lines SET received_quantity = 1")
            .await
            .is_ok(),
        "receiving may still move"
    );
    assert!(
        q("UPDATE purchase_orders SET status = 'draft'")
            .await
            .is_err(),
        "approved -> draft"
    );

    // Goods already received block cancellation.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        cancel(&mut tx, &a, id).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cancel_is_final(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = create(&mut tx, &a, input(&w, vec![line(w.p1, "1", "1")]))
        .await
        .unwrap()
        .header
        .id;
    assert_eq!(
        cancel(&mut tx, &a, id).await.unwrap().header.status,
        "cancelled"
    );
    assert!(matches!(
        approve(&mut tx, &a, id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        cancel(&mut tx, &a, id).await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert!(
        sqlx::query("UPDATE purchase_orders SET status = 'approved'")
            .execute(&pool)
            .await
            .is_err(),
        "db: cancelled -> approved"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_or_use_each_others_orders(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let id = create(&mut tx, &actor(&a), input(&a, vec![line(a.p1, "1", "1")]))
        .await
        .unwrap()
        .header
        .id;
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        0
    );
    assert!(matches!(get(&mut tx, id).await, Err(ApiError::NotFound(_))));
    assert!(matches!(
        approve(&mut tx, &actor(&b), id).await,
        Err(ApiError::NotFound(_))
    ));
    // B cannot order from A's supplier or into A's warehouse (RLS hides them).
    let r = create(
        &mut tx,
        &actor(&b),
        PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            supplier_id: a.supplier,
            ..input(&b, vec![line(b.p1, "1", "1")])
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))));
    let r = create(
        &mut tx,
        &actor(&b),
        PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            warehouse_id: a.warehouse,
            ..input(&b, vec![line(b.p1, "1", "1")])
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn creator_cannot_approve_own_order(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "1")]))
        .await
        .unwrap()
        .header
        .id;
    let err = approve(&mut tx, &actor(&w), id).await.unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("segregation")),
        "{err:?}"
    );
    assert_eq!(
        approve(&mut tx, &approver(&w), id)
            .await
            .unwrap()
            .header
            .approved_by,
        Some(w.approver)
    );
    tx.commit().await.unwrap();

    // The database backs the rule up even if application code were bypassed.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id2 = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "1")]))
        .await
        .unwrap()
        .header
        .id;
    tx.commit().await.unwrap();
    let r = sqlx::query(
        "UPDATE purchase_orders SET status = 'approved', approved_by = created_by WHERE id = $1",
    )
    .bind(id2)
    .execute(&pool)
    .await;
    assert!(r.is_err(), "db: approver = creator");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tax_is_computed_per_line_and_units_convert(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    // A second unit and a conversion: 1 BOX = 12 KG (the products' unit).
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let kg: Uuid = sqlx::query_scalar("SELECT id FROM units_of_measure WHERE code = 'KG'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let bx = atlas_master_data::create_unit(
        &mut tx,
        &a,
        atlas_master_data::NewUnit {
            code: "BOX".into(),
            name: "Box".into(),
        },
    )
    .await
    .unwrap();
    let conv = atlas_master_data::create_unit_conversion(
        &mut tx,
        &a,
        atlas_master_data::NewUnitConversion {
            from_unit_id: bx.id,
            to_unit_id: kg,
            factor: d("12"),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (conv.from_code.as_str(), conv.to_code.as_str()),
        ("BOX", "KG")
    );
    // No reverse conversion exists, and a unit cannot convert to itself.
    assert!(atlas_master_data::create_unit_conversion(
        &mut tx,
        &a,
        atlas_master_data::NewUnitConversion {
            from_unit_id: kg,
            to_unit_id: kg,
            factor: d("1")
        },
    )
    .await
    .is_err());
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // 2 BOX at 100 with 18% tax: base quantity 24 KG, line 200.00, tax 36.00.
    // 3 KG at 0.3333 with 5% tax: line 1.00, tax 0.05 (1.00 x 5%).
    let po = create(
        &mut tx,
        &a,
        input(
            &w,
            vec![
                NewLine {
                    unit_id: Some(bx.id),
                    tax_rate: Some(d("18")),
                    ..line(w.p1, "2", "100")
                },
                NewLine {
                    tax_rate: Some(d("5")),
                    ..line(w.p2, "3", "0.3333")
                },
            ],
        ),
    )
    .await
    .unwrap();
    let (l1, l2) = (&po.lines[0], &po.lines[1]);
    assert_eq!(
        (l1.unit_code.as_str(), l1.base_unit_code.as_str()),
        ("BOX", "KG")
    );
    assert_eq!(
        (
            l1.base_quantity,
            l1.uom_factor,
            l1.line_total,
            l1.tax_amount
        ),
        (d("24"), d("12"), d("200.00"), d("36.00"))
    );
    assert_eq!(
        (l2.base_quantity, l2.line_total, l2.tax_amount),
        (d("3"), d("1.00"), d("0.05"))
    );
    assert_eq!(
        (po.subtotal, po.tax_total, po.total),
        (d("201.00"), d("36.05"), d("237.05"))
    );
    let listed = list(&mut tx, &ListParams::default()).await.unwrap();
    assert_eq!(listed.items[0].total, d("237.05"));

    // Invalid: tax over 100, 3 decimals; a unit with no conversion; inactive-free unknown unit.
    for tax in ["100.01", "-1", "5.005"] {
        let r = create(
            &mut tx,
            &a,
            input(
                &w,
                vec![NewLine {
                    tax_rate: Some(d(tax)),
                    ..line(w.p1, "1", "1")
                }],
            ),
        )
        .await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "tax {tax}");
    }
    let r = create(
        &mut tx,
        &a,
        input(
            &w,
            vec![NewLine {
                unit_id: Some(Uuid::new_v4()),
                ..line(w.p1, "1", "1")
            }],
        ),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "unknown unit");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn list_searches_filters_and_pages(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let mut ids = vec![];
    for _ in 0..5 {
        ids.push(
            create(&mut tx, &a, input(&w, vec![line(w.p1, "1", "1")]))
                .await
                .unwrap()
                .header
                .id,
        );
    }
    approve(&mut tx, &approver(&w), ids[0]).await.unwrap();
    let p = |q: Option<&str>, status: Option<&str>, limit, offset| ListParams {
        q: q.map(Into::into),
        status: status.map(Into::into),
        limit,
        offset,
        ..Default::default()
    };

    let page = list(&mut tx, &p(None, None, Some(2), Some(0)))
        .await
        .unwrap();
    assert_eq!((page.items.len(), page.total), (2, 5));
    assert_eq!(page.items[0].number, "PO-000005"); // newest first
    let last = list(&mut tx, &p(None, None, Some(2), Some(4)))
        .await
        .unwrap();
    assert_eq!(
        (last.items.len(), last.items[0].number.as_str()),
        (1, "PO-000001")
    );

    assert_eq!(
        list(&mut tx, &p(Some("po-000003"), None, None, None))
            .await
            .unwrap()
            .total,
        1
    );
    assert_eq!(
        list(&mut tx, &p(Some("supplier"), None, None, None))
            .await
            .unwrap()
            .total,
        5
    ); // supplier name
    assert_eq!(
        list(&mut tx, &p(None, Some("approved"), None, None))
            .await
            .unwrap()
            .total,
        1
    );
    // Status tabs: counts per status for the search text, never filtered by status itself.
    let counts = |c: Vec<StatusCount>| {
        c.into_iter()
            .map(|x| (x.status, x.count))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        counts(status_counts(&mut tx, None).await.unwrap()),
        vec![("approved".to_string(), 1), ("draft".to_string(), 4)]
    );
    assert_eq!(
        counts(status_counts(&mut tx, Some("po-000001")).await.unwrap()),
        vec![("approved".to_string(), 1)]
    );
    assert!(status_counts(&mut tx, Some("no such order"))
        .await
        .unwrap()
        .is_empty());
    // `%` and `_` are searched literally, not as wildcards.
    assert_eq!(
        list(&mut tx, &p(Some("%"), None, None, None))
            .await
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        list(&mut tx, &p(Some("PO_00000"), None, None, None))
            .await
            .unwrap()
            .total,
        0
    );

    // Sorting: by the whitelisted column, ascending or descending, with paging applied after.
    let by = |sort: &str, dir: Option<&str>| ListParams {
        sort: Some(sort.into()),
        dir: dir.map(Into::into),
        limit: Some(2),
        ..Default::default()
    };
    let asc = list(&mut tx, &by("number", None)).await.unwrap();
    assert_eq!(asc.items[0].number, "PO-000001"); // asc once a sort is given
    let desc = list(&mut tx, &by("number", Some("desc"))).await.unwrap();
    assert_eq!(desc.items[0].number, "PO-000005");
    assert_eq!(
        list(&mut tx, &by("status", Some("asc")))
            .await
            .unwrap()
            .items[0]
            .status,
        "approved"
    );
    for col in ["date", "company", "supplier", "total"] {
        list(&mut tx, &by(col, Some("desc"))).await.unwrap();
    }
    // Anything off the list is refused, including attempts to smuggle SQL through the column or direction.
    for (sort, dir) in [
        ("po.number; DROP TABLE purchase_orders", None),
        ("nope", None),
        ("number", Some("sideways")),
        ("number", Some("asc; --")),
    ] {
        let bad = ListParams {
            sort: Some(sort.into()),
            dir: dir.map(Into::into),
            ..Default::default()
        };
        assert!(
            matches!(list(&mut tx, &bad).await, Err(ApiError::Validation(_))),
            "{sort} {dir:?}"
        );
    }

    for bad in [
        p(None, None, Some(0), None),
        p(None, None, Some(201), None),
        p(None, None, None, Some(-1)),
        p(None, Some("nope"), None, None),
    ] {
        assert!(matches!(
            list(&mut tx, &bad).await,
            Err(ApiError::Validation(_))
        ));
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn each_company_in_a_tenant_has_its_own_numbers_ledger_and_stock(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (co2, wh2) = second_company(&pool, &w, "Second Co").await;
    let a = actor(&w);

    // One order per company, both numbered PO-000001; the second company's order uses its own warehouse.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let po1 = create(&mut tx, &a, input(&w, vec![line(w.p1, "10", "1")]))
        .await
        .unwrap();
    let in2 = PurchaseOrderInput {
        order_date: None,
        exchange_rate: None,
        warehouse_id: wh2,
        ..input(&w, vec![line(w.p1, "10", "1")])
    };
    let po2 = create(&mut tx, &a, in2).await.unwrap();
    let po1b = create(&mut tx, &a, input(&w, vec![line(w.p2, "1", "1")]))
        .await
        .unwrap();
    assert_eq!(
        (po1.header.number.as_str(), po1.header.company_id),
        ("PO-000001", w.company)
    );
    assert_eq!(
        (po2.header.number.as_str(), po2.header.company_id),
        ("PO-000001", co2)
    );
    assert_eq!(po1b.header.number, "PO-000002"); // company 1 carries on, independent of company 2
    assert_eq!(po2.header.company_name, "Second Co");
    for id in [po1.header.id, po2.header.id] {
        approve(&mut tx, &approver(&w), id).await.unwrap();
    }
    tx.commit().await.unwrap();

    // Receiving: receipt numbers are per company, and each company's stock is booked in its own books.
    for (po, key) in [(&po1, "a"), (&po2, "b")] {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let r = ReceiptInput {
            received_on: None,
            notes: None,
            lines: vec![ReceiptLineInput {
                purchase_order_line_id: po.lines[0].id,
                quantity: d("4"),
            }],
        };
        let Received::Created(g) = receive(&mut tx, &a, po.header.id, key, r).await.unwrap() else {
            panic!()
        };
        assert_eq!(g.header.number, "GR-000001");
        tx.commit().await.unwrap();
    }
    let rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT company_id, warehouse_id, quantity::text FROM stock_movements ORDER BY company_id, quantity",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r.0 == w.company && r.1 == w.warehouse));
    assert!(rows.iter().any(|r| r.0 == co2 && r.1 == wh2));
    let balances: i64 = sqlx::query_scalar("SELECT count(*) FROM stock_balances b JOIN warehouses w ON w.id = b.warehouse_id AND w.company_id = b.company_id")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balances, 2);

    // The database refuses a ledger row whose company differs from its warehouse's company.
    let mismatched = sqlx::query(
        "INSERT INTO stock_movements (tenant_id, company_id, product_id, warehouse_id, quantity, movement_type, source_type, source_id, created_by)
         VALUES ($1, $2, $3, $4, 1, 'adjustment', 'test', gen_random_uuid(), $5)",
    )
    .bind(w.tenant)
    .bind(w.company)
    .bind(w.p1)
    .bind(wh2)
    .bind(w.user)
    .execute(&pool)
    .await;
    assert!(
        mismatched.is_err(),
        "company must match the warehouse's company"
    );
}
