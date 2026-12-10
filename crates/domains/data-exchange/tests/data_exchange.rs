use atlas_audit::Actor;
use atlas_data_exchange::exports::{self, csv_cell, Export};
use atlas_data_exchange::imports::Kind;
use atlas_database::begin_tenant;
use atlas_finance::PeriodInput;
use atlas_master_data::imports::{commit, validate, ImportReport, ImportRequest};
use atlas_master_data::{create_product, create_unit, NewProduct, NewUnit};
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    user: Uuid,
}

fn act(w: &W) -> Actor<'static> {
    Actor {
        user_id: w.user,
        request_id: "t",
    }
}

fn req(rows: &[&[(&str, &str)]]) -> ImportRequest {
    ImportRequest {
        rows: rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect::<BTreeMap<_, _>>()
            })
            .collect(),
        skip_existing: false,
    }
}

/// A tenant with one company, an open period for 2026 and a closed one for 2025, unit PCS, products P1 P2 P3 and
/// warehouse WH1. Committed.
async fn world(pool: &PgPool) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('T') RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'u') RETURNING id",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await
    .unwrap();
    let w = W { tenant, user };
    let a = act(&w);
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    for (name, s, e) in [
        ("2025", "2025-01-01", "2025-12-31"),
        ("2026", "2026-01-01", "2026-12-31"),
    ] {
        let p = atlas_finance::create_period(
            &mut tx,
            &a,
            PeriodInput {
                company_id: co.id,
                name: name.into(),
                start_date: s.parse().unwrap(),
                end_date: e.parse().unwrap(),
            },
        )
        .await
        .unwrap();
        if name == "2025" {
            atlas_finance::close_period(&mut tx, &a, p.id)
                .await
                .unwrap();
        }
    }
    let unit = create_unit(
        &mut tx,
        &a,
        NewUnit {
            code: "PCS".into(),
            name: "Pieces".into(),
        },
    )
    .await
    .unwrap();
    for sku in ["P1", "P2", "P3"] {
        create_product(
            &mut tx,
            &a,
            NewProduct {
                sku: sku.into(),
                name: sku.into(),
                unit_id: unit.id,
                extensions: None,
            },
        )
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES ($1, $2, 'WH1', 'Main')",
    )
    .bind(tenant)
    .bind(co.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    w
}

/// Commits an import the way the API does: keep the transaction only when nothing failed.
async fn run(pool: &PgPool, w: &W, kind: Kind, r: &ImportRequest) -> ImportReport {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let rep = commit(&mut tx, &act(w), kind, r).await.unwrap();
    if rep.committed {
        tx.commit().await.unwrap();
    } else {
        tx.rollback().await.unwrap();
    }
    rep
}

async fn count(pool: &PgPool, w: &W, sql: &'static str) -> i64 {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn accounts_import_parent_first_and_bad_row_rolls_everything_back(pool: PgPool) {
    let w = world(&pool).await;
    let head: &[(&str, &str)] = &[
        ("code", "1000"),
        ("name", "Assets"),
        ("account_type", "asset"),
        ("postable", "false"),
    ];
    let child: &[(&str, &str)] = &[
        ("code", "1100"),
        ("name", "Bank"),
        ("account_type", "asset"),
        ("parent_code", "1000"),
    ];
    let bad: &[(&str, &str)] = &[("code", "9"), ("name", "Odd"), ("account_type", "wizard")];

    let r = run(&pool, &w, Kind::Accounts, &req(&[head, child, bad])).await;
    assert!(!r.committed);
    assert_eq!((r.issues.len(), r.issues[0].row), (1, 3));
    assert_eq!(count(&pool, &w, "SELECT count(*) FROM accounts").await, 0);

    // A child listed before its parent is refused with a hint.
    let r = run(&pool, &w, Kind::Accounts, &req(&[child, head])).await;
    assert!(
        r.issues[0].message.contains("parent account"),
        "{}",
        r.issues[0].message
    );

    let r = run(&pool, &w, Kind::Accounts, &req(&[head, child])).await;
    assert!((r.committed, r.created) == (true, 2), "{:?}", r.issues);
    assert_eq!(
        count(
            &pool,
            &w,
            "SELECT count(*) FROM audit_logs WHERE action = 'account.created'"
        )
        .await,
        2
    );
    assert_eq!(
        count(
            &pool,
            &w,
            "SELECT count(*) FROM audit_logs WHERE action = 'import.completed'"
        )
        .await,
        1
    );
    // Importing the same codes again is a conflict.
    let r = run(&pool, &w, Kind::Accounts, &req(&[head])).await;
    assert_eq!(r.issues[0].kind, "conflict");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cost_centres_import_checks_parent(pool: PgPool) {
    let w = world(&pool).await;
    let r = run(
        &pool,
        &w,
        Kind::CostCentres,
        &req(&[
            &[("code", "OPS"), ("name", "Ops")],
            &[("code", "X"), ("name", "X"), ("parent_code", "NOPE")],
        ]),
    )
    .await;
    assert!(!r.committed && r.issues.len() == 1 && r.issues[0].row == 2);
    assert_eq!(
        count(&pool, &w, "SELECT count(*) FROM cost_centres").await,
        0
    );
    let r = run(
        &pool,
        &w,
        Kind::CostCentres,
        &req(&[
            &[("code", "OPS"), ("name", "Ops")],
            &[("code", "OPS1"), ("name", "Ops 1"), ("parent_code", "OPS")],
        ]),
    )
    .await;
    assert!(r.committed);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn opening_stock_posts_dated_opening_movements_and_refuses_closed_periods(pool: PgPool) {
    let w = world(&pool).await;
    let ok: &[(&str, &str)] = &[
        ("warehouse_code", "WH1"),
        ("product_sku", "p1"),
        ("quantity", "10"),
        ("unit_cost", "2.5"),
        ("as_of", "2026-01-01"),
    ];
    let closed: &[(&str, &str)] = &[
        ("warehouse_code", "WH1"),
        ("product_sku", "P2"),
        ("quantity", "5"),
        ("as_of", "2025-12-31"),
    ];
    let r = run(&pool, &w, Kind::OpeningStock, &req(&[ok, closed])).await;
    assert!(!r.committed);
    assert_eq!(r.issues.len(), 1);
    assert!(
        r.issues[0].message.contains("closed"),
        "{}",
        r.issues[0].message
    );
    assert_eq!(
        count(&pool, &w, "SELECT count(*) FROM stock_movements").await,
        0,
        "a bad row writes nothing"
    );

    let unknown: &[(&str, &str)] = &[
        ("warehouse_code", "NOPE"),
        ("product_sku", "P2"),
        ("quantity", "5"),
        ("as_of", "2026-01-01"),
    ];
    let zero: &[(&str, &str)] = &[
        ("warehouse_code", "WH1"),
        ("product_sku", "P2"),
        ("quantity", "0"),
        ("as_of", "2026-01-01"),
    ];
    let r = run(&pool, &w, Kind::OpeningStock, &req(&[unknown, zero])).await;
    assert_eq!(r.issues.len(), 2);

    let r = run(&pool, &w, Kind::OpeningStock, &req(&[ok])).await;
    assert!(r.committed, "{:?}", r.issues);
    assert_eq!(count(&pool, &w, "SELECT count(*) FROM stock_movements WHERE movement_type = 'opening' AND created_at::date = '2026-01-01' AND unit_cost = 2.5").await, 1);
    assert_eq!(
        count(&pool, &w, "SELECT quantity::int8 FROM stock_balances").await,
        10
    );
    assert_eq!(
        count(
            &pool,
            &w,
            "SELECT count(*) FROM audit_logs WHERE action = 'stock.opening_posted'"
        )
        .await,
        1
    );
    // Opening the same pair twice is a conflict, not a double count.
    assert_eq!(
        run(&pool, &w, Kind::OpeningStock, &req(&[ok])).await.issues[0].kind,
        "conflict"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn boms_are_grouped_by_finished_product(pool: PgPool) {
    let w = world(&pool).await;
    let l =
        |p: &'static str, c: &'static str, q: &'static str| -> Vec<(&'static str, &'static str)> {
            vec![
                ("product_sku", p),
                ("component_sku", c),
                ("quantity_per", q),
            ]
        };
    let (a, b, c3) = (
        l("P1", "P2", "2"),
        l("P1", "P3", "1.5"),
        l("P2", "NOPE", "1"),
    );
    let r = run(&pool, &w, Kind::Boms, &req(&[&a, &b, &c3])).await;
    assert!(!r.committed);
    assert_eq!((r.issues.len(), r.issues[0].row), (1, 3));
    assert_eq!(count(&pool, &w, "SELECT count(*) FROM boms").await, 0);

    let r = run(&pool, &w, Kind::Boms, &req(&[&a, &b])).await;
    assert!(r.committed && r.created == 1, "{:?}", r.issues);
    assert_eq!(count(&pool, &w, "SELECT count(*) FROM bom_lines").await, 2);
    assert_eq!(
        run(&pool, &w, Kind::Boms, &req(&[&a])).await.issues[0].kind,
        "conflict"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn opening_balances_must_balance_and_post_one_journal(pool: PgPool) {
    let w = world(&pool).await;
    let acc = |code: &'static str, ty: &'static str| -> Vec<(&'static str, &'static str)> {
        vec![("code", code), ("name", code), ("account_type", ty)]
    };
    let (bank, cap) = (acc("1100", "asset"), acc("3000", "equity"));
    assert!(
        run(&pool, &w, Kind::Accounts, &req(&[&bank, &cap]))
            .await
            .committed
    );

    let row =
        |a: &'static str, d: &'static str, c: &'static str| -> Vec<(&'static str, &'static str)> {
            vec![
                ("entry_date", "2026-01-01"),
                ("account_code", a),
                ("debit", d),
                ("credit", c),
            ]
        };
    let unbalanced = [row("1100", "100", "0"), row("3000", "0", "90")];
    let r = run(
        &pool,
        &w,
        Kind::OpeningBalances,
        &req(&[&unbalanced[0], &unbalanced[1]]),
    )
    .await;
    assert!(!r.committed);
    assert!(
        r.issues[0].message.contains("do not balance"),
        "{}",
        r.issues[0].message
    );
    assert_eq!(
        count(&pool, &w, "SELECT count(*) FROM journal_entries").await,
        0
    );

    let balanced = [row("1100", "100", "0"), row("3000", "0", "100")];
    let r = run(
        &pool,
        &w,
        Kind::OpeningBalances,
        &req(&[&balanced[0], &balanced[1]]),
    )
    .await;
    assert!(r.committed, "{:?}", r.issues);
    assert_eq!(count(&pool, &w, "SELECT count(*) FROM journal_entries WHERE memo = 'Opening balances' AND status = 'draft'").await, 1);
    assert_eq!(
        count(&pool, &w, "SELECT count(*) FROM journal_lines").await,
        2
    );
    assert_eq!(
        run(
            &pool,
            &w,
            Kind::OpeningBalances,
            &req(&[&balanced[0], &balanced[1]])
        )
        .await
        .issues[0]
            .kind,
        "conflict"
    );

    // Validate never keeps anything.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = validate(
        &mut tx,
        &act(&w),
        Kind::CostCentres,
        &req(&[&[("code", "V"), ("name", "V")]]),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(r.created, 1);
    assert_eq!(
        count(&pool, &w, "SELECT count(*) FROM cost_centres").await,
        0
    );
}

#[test]
fn csv_cells_are_safe_against_formula_injection() {
    for s in ["=1+1", "+1", "@SUM(A1)", "-cmd", "\tx", "\rx"] {
        assert!(
            csv_cell(s).starts_with('\'') || csv_cell(s).starts_with("\"'"),
            "{s} -> {}",
            csv_cell(s)
        );
    }
    assert_eq!(csv_cell("-5.25"), "-5.25");
    assert_eq!(csv_cell("-5."), "'-5.");
    assert_eq!(csv_cell("a,\"b\""), "\"a,\"\"b\"\"\"");
    assert_eq!(csv_cell("plain"), "plain");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn export_defuses_formulas_filters_dates_and_audits(pool: PgPool) {
    let w = world(&pool).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_master_data::create_supplier(
        &mut tx,
        &act(&w),
        atlas_master_data::NewSupplier {
            code: "S1".into(),
            name: "=HYPERLINK(\"x\")".into(),
            email: None,
            phone: None,
            extensions: None,
        },
    )
    .await
    .unwrap();
    let out = exports::run(&mut tx, &act(&w), Export::Suppliers, None, None)
        .await
        .unwrap();
    assert_eq!(out.rows, 1);
    assert!(out
        .csv
        .starts_with("\u{feff}code,name,email,phone,active,created_at\r\n"));
    assert!(
        out.csv.contains("S1,\"'=HYPERLINK(\"\"x\"\")\""),
        "{}",
        out.csv
    );
    let none = exports::run(
        &mut tx,
        &act(&w),
        Export::Suppliers,
        Some("2999-01-01".parse().unwrap()),
        None,
    )
    .await
    .unwrap();
    assert_eq!(none.rows, 0);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'export.completed' AND metadata->>'entity' = 'suppliers'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 2);
    // Every export statement runs against the real schema.
    for e in exports::ALL {
        exports::run(&mut tx, &act(&w), e, None, None)
            .await
            .unwrap();
    }
}
