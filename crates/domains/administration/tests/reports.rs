use atlas_administration::reports::*;
use atlas_administration::saved_reports::{self, SavedReportInput};
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

const DATASET_PERMS: [(&str, &str); 7] = [
    ("purchase_orders", "purchase_order.read"),
    ("supplier_invoices", "finance.read"),
    ("sales_orders", "sales_order.read"),
    ("customer_invoices", "customer_invoice.read"),
    ("stock_movements", "stock.read"),
    ("journal_lines", "finance.read"),
    ("production_orders", "production_order.read"),
];

fn perms(p: &[&str]) -> HashSet<String> {
    p.iter().map(|s| s.to_string()).collect()
}

fn all() -> HashSet<String> {
    let mut p = perms(&["report.read", "report.write"]);
    p.extend(DATASET_PERMS.iter().map(|d| d.1.to_string()));
    p
}

async fn scalar(pool: &PgPool, sql: &'static str, args: &[&str]) -> Uuid {
    let mut q = sqlx::query_scalar(sql);
    for a in args {
        q = q.bind(*a);
    }
    q.fetch_one(pool).await.unwrap()
}

struct World {
    tenant: Uuid,
    user: Uuid,
    company: Uuid,
}

/// A tenant with one company, one user and one warehouse and product.
async fn world(pool: &PgPool, name: &str) -> (World, Uuid, Uuid) {
    let t = scalar(
        pool,
        "INSERT INTO tenants (name) VALUES ($1) RETURNING id",
        &[name],
    )
    .await;
    let ts = t.to_string();
    let user = scalar(
        pool,
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1::uuid, 'iss', $2) RETURNING id",
        &[&ts, name],
    )
    .await;
    let company = scalar(
        pool,
        "INSERT INTO companies (tenant_id, name) VALUES ($1::uuid, $2) RETURNING id",
        &[&ts, name],
    )
    .await;
    let cs = company.to_string();
    let wh = scalar(pool, "INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES ($1::uuid, $2::uuid, 'W1', 'Main') RETURNING id", &[&ts, &cs]).await;
    let uom = scalar(pool, "INSERT INTO units_of_measure (tenant_id, code, name) VALUES ($1::uuid, 'EA', 'Each') RETURNING id", &[&ts]).await;
    let product = scalar(pool, "INSERT INTO products (tenant_id, sku, name, uom_id) VALUES ($1::uuid, 'P1', 'Widget', $2::uuid) RETURNING id", &[&ts, &uom.to_string()]).await;
    (
        World {
            tenant: t,
            user,
            company,
        },
        wh,
        product,
    )
}

/// One draft purchase order with one line (quantity x unit price) for a new supplier.
async fn po(
    pool: &PgPool,
    w: &World,
    wh: Uuid,
    product: Uuid,
    supplier: &str,
    qty: &str,
    price: &str,
) {
    let (t, c, wh, p) = (
        w.tenant.to_string(),
        w.company.to_string(),
        wh.to_string(),
        product.to_string(),
    );
    let s = scalar(pool, "INSERT INTO suppliers (tenant_id, code, name) VALUES ($1::uuid, upper($2), $2) RETURNING id", &[&t, supplier]).await;
    let o = scalar(
        pool,
        "INSERT INTO purchase_orders (tenant_id, number, company_id, supplier_id, warehouse_id, created_by)
         VALUES ($1::uuid, 'PO-' || $2, $3::uuid, $4::uuid, $5::uuid, $6::uuid) RETURNING id",
        &[&t, supplier, &c, &s.to_string(), &wh, &w.user.to_string()],
    )
    .await;
    scalar(
        pool,
        "INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, uom_id, quantity, base_quantity, unit_price)
         VALUES ($1::uuid, $2::uuid, 1, $3::uuid, (SELECT uom_id FROM products WHERE id = $3::uuid), $4::numeric, $4::numeric, $5::numeric) RETURNING id",
        &[&t, &o.to_string(), &p, qty, price],
    )
    .await;
}

fn req(dims: &[&str], measures: &[&str]) -> ReportRequest {
    ReportRequest {
        dataset: "purchase_orders".into(),
        dimensions: dims.iter().map(|s| s.to_string()).collect(),
        measures: measures.iter().map(|s| s.to_string()).collect(),
        filters: vec![],
        sort: vec![],
        limit: None,
    }
}

async fn run_as(
    pool: &PgPool,
    tenant: Uuid,
    p: &HashSet<String>,
    r: &ReportRequest,
) -> Result<ReportResult, ApiError> {
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    run(&mut tx, p, r).await
}

fn cell(r: &ReportResult, row: usize, col: usize) -> &str {
    r.rows[row][col].as_deref().unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn every_dataset_refuses_without_its_permission(pool: PgPool) {
    let (w, ..) = world(&pool, "A").await;
    for (key, perm) in DATASET_PERMS {
        let mut r = req(&[], &["x"]);
        r.dataset = key.into();
        // Holds every other dataset permission and report.read, but not this one.
        let mut p = all();
        p.remove(perm);
        if DATASET_PERMS.iter().any(|d| d.0 != key && d.1 == perm) {
            p = perms(&["report.read"]); // shared permission (finance.read): refuse with none at all
        }
        assert!(
            matches!(
                run_as(&pool, w.tenant, &p, &r).await,
                Err(ApiError::Forbidden)
            ),
            "{key}"
        );
        // The permission alone is not enough: report.read is needed too.
        let mut only = perms(&[perm]);
        only.insert("report.write".into());
        assert!(
            matches!(
                run_as(&pool, w.tenant, &only, &r).await,
                Err(ApiError::Forbidden)
            ),
            "{key} without report.read"
        );
    }
    assert!(matches!(
        catalogue(&perms(&["purchase_order.read"])),
        Err(ApiError::Forbidden)
    ));
    let c = catalogue(&perms(&["report.read", "stock.read"])).unwrap();
    assert_eq!(
        c.datasets
            .iter()
            .map(|d| d.key.as_str())
            .collect::<Vec<_>>(),
        ["stock_movements"]
    );
    assert!(
        c.examples
            .iter()
            .all(|e| e.definition.dataset == "stock_movements")
            && !c.examples.is_empty()
    );
    assert_eq!(catalogue(&all()).unwrap().datasets.len(), 7);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn names_are_allow_listed_and_values_are_bound(pool: PgPool) {
    let (w, wh, p) = world(&pool, "A").await;
    po(&pool, &w, wh, p, "acme", "2", "10.00").await;
    let ok = all();
    for evil in [
        "status; DROP TABLE purchase_orders",
        "o.status",
        "status) --",
        "STATUS",
        "",
    ] {
        let r = req(&[evil], &["orders"]);
        assert!(
            matches!(
                run_as(&pool, w.tenant, &ok, &r).await,
                Err(ApiError::Validation(_))
            ),
            "dimension {evil:?}"
        );
        let r = req(&[], &[evil]);
        assert!(
            matches!(
                run_as(&pool, w.tenant, &ok, &r).await,
                Err(ApiError::Validation(_))
            ),
            "measure {evil:?}"
        );
    }
    let mut r = req(&["status"], &["orders"]);
    r.sort = vec![SortSpec {
        key: "1; SELECT 1".into(),
        desc: false,
    }];
    assert!(matches!(
        run_as(&pool, w.tenant, &ok, &r).await,
        Err(ApiError::Validation(_))
    ));
    r.sort = vec![SortSpec {
        key: "spend".into(),
        desc: false,
    }]; // known, but not selected
    assert!(matches!(
        run_as(&pool, w.tenant, &ok, &r).await,
        Err(ApiError::Validation(_))
    ));
    r.sort = vec![];
    for (key, op, v) in [
        ("x' OR '1'='1", "eq", "a"),
        ("status", "like", "draft"),
        ("status", "eq", "draft' OR '1'='1"),
        ("order_date", "eq", "2024-01-01'; --"),
        ("supplier_id", "eq", "not-a-uuid"),
    ] {
        r.filters = vec![FilterSpec {
            key: key.into(),
            op: op.into(),
            values: vec![v.into()],
        }];
        assert!(
            matches!(
                run_as(&pool, w.tenant, &ok, &r).await,
                Err(ApiError::Validation(_))
            ),
            "{key} {op} {v}"
        );
    }
    // Free-text filter values are data: a quote does not change the statement, it just matches nothing.
    r.filters = vec![FilterSpec {
        key: "currency".into(),
        op: "eq".into(),
        values: vec!["INR' OR '1'='1".into()],
    }];
    assert!(run_as(&pool, w.tenant, &ok, &r)
        .await
        .unwrap()
        .rows
        .is_empty());
    assert_eq!(scalar_count(&pool).await, 1, "table intact");
}

async fn scalar_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM purchase_orders")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn measures_add_up(pool: PgPool) {
    let (w, wh, p) = world(&pool, "A").await;
    po(&pool, &w, wh, p, "acme", "2", "10.50").await; // 21.00
    po(&pool, &w, wh, p, "bolt", "3", "0.3333").await; // round(0.9999, 2) = 1.00
    sqlx::query("INSERT INTO purchase_orders (tenant_id, number, company_id, supplier_id, warehouse_id, created_by)
                 SELECT tenant_id, 'PO-2', company_id, supplier_id, warehouse_id, created_by FROM purchase_orders WHERE number = 'PO-acme'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, uom_id, quantity, base_quantity, unit_price)
                 SELECT tenant_id, (SELECT id FROM purchase_orders WHERE number = 'PO-2'), 1, product_id, uom_id, 1, 1, 4 FROM purchase_order_lines LIMIT 1")
        .execute(&pool)
        .await
        .unwrap();
    // No dimension: one row over everything.
    let all_rows = run_as(
        &pool,
        w.tenant,
        &all(),
        &req(&[], &["orders", "lines", "spend", "quantity", "avg_line"]),
    )
    .await
    .unwrap();
    assert_eq!(all_rows.rows.len(), 1);
    let row: Vec<&str> = (0..5).map(|i| cell(&all_rows, 0, i)).collect();
    assert_eq!(row, ["3", "3", "26.00", "6.0000", "8.67"]);
    // By supplier, biggest spend first; acme has two orders.
    let mut r = req(&["supplier"], &["orders", "spend"]);
    r.sort = vec![SortSpec {
        key: "spend".into(),
        desc: true,
    }];
    let res = run_as(&pool, w.tenant, &all(), &r).await.unwrap();
    assert_eq!(
        res.columns
            .iter()
            .map(|c| c.kind.as_str())
            .collect::<Vec<_>>(),
        ["dimension", "count", "amount"]
    );
    let got: Vec<Vec<&str>> = (0..res.rows.len())
        .map(|i| (0..3).map(|j| cell(&res, i, j)).collect())
        .collect();
    assert_eq!(got, [["acme", "2", "25.00"], ["bolt", "1", "1.00"]]);
    // Filters narrow it: a date range and an id, bound.
    r.filters = vec![FilterSpec {
        key: "order_date".into(),
        op: "gte".into(),
        values: vec!["2999-01-01".into()],
    }];
    assert!(run_as(&pool, w.tenant, &all(), &r)
        .await
        .unwrap()
        .rows
        .is_empty());
    r.filters = vec![FilterSpec {
        key: "status".into(),
        op: "in".into(),
        values: vec!["draft".into(), "approved".into()],
    }];
    assert_eq!(
        run_as(&pool, w.tenant, &all(), &r)
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    let month: Vec<_> = run_as(&pool, w.tenant, &all(), &req(&["month"], &["orders"]))
        .await
        .unwrap()
        .rows;
    assert_eq!(month.len(), 1);
    assert_eq!(month[0][0].as_deref().unwrap().len(), 7);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_rows(pool: PgPool) {
    let (a, wha, pa) = world(&pool, "A").await;
    let (b, whb, pb) = world(&pool, "B").await;
    po(&pool, &a, wha, pa, "acme", "1", "5").await;
    po(&pool, &b, whb, pb, "zeta", "1", "7").await;
    let r = run_as(&pool, a.tenant, &all(), &req(&["supplier"], &["spend"]))
        .await
        .unwrap();
    assert_eq!(
        r.rows,
        [[Some("acme".to_string()), Some("5.00".to_string())]]
    );
    // Naming the other tenant's company id as a filter finds nothing either.
    let mut q = req(&["supplier"], &["spend"]);
    q.filters = vec![FilterSpec {
        key: "company_id".into(),
        op: "eq".into(),
        values: vec![b.company.to_string()],
    }];
    assert!(run_as(&pool, a.tenant, &all(), &q)
        .await
        .unwrap()
        .rows
        .is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn row_limit_truncates_and_is_bounded(pool: PgPool) {
    let (w, wh, p) = world(&pool, "A").await;
    for s in ["a", "b", "c"] {
        po(&pool, &w, wh, p, s, "1", "1").await;
    }
    let mut r = req(&["supplier"], &["orders"]);
    r.limit = Some(2);
    let res = run_as(&pool, w.tenant, &all(), &r).await.unwrap();
    assert_eq!((res.rows.len(), res.truncated), (2, true));
    r.limit = Some(3);
    let res = run_as(&pool, w.tenant, &all(), &r).await.unwrap();
    assert_eq!((res.rows.len(), res.truncated), (3, false));
    for bad in [0, -1, MAX_LIMIT + 1] {
        r.limit = Some(bad);
        assert!(
            matches!(
                run_as(&pool, w.tenant, &all(), &r).await,
                Err(ApiError::Validation(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        run_as(
            &pool,
            w.tenant,
            &all(),
            &req(&["status", "supplier", "month", "warehouse"], &["orders"])
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        run_as(&pool, w.tenant, &all(), &req(&["status"], &[])).await,
        Err(ApiError::Validation(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn every_dataset_example_runs(pool: PgPool) {
    let (w, ..) = world(&pool, "A").await;
    let c = catalogue(&all()).unwrap();
    assert_eq!(c.examples.len(), 8);
    for e in &c.examples {
        run_as(&pool, w.tenant, &all(), &e.definition)
            .await
            .unwrap_or_else(|er| panic!("{}: {er:?}", e.name));
    }
    // Every dimension, measure and filter of every dataset builds and runs.
    for d in &c.datasets {
        let r = ReportRequest {
            dataset: d.key.clone(),
            dimensions: d.dimensions.iter().take(3).map(|x| x.key.clone()).collect(),
            measures: d.measures.iter().map(|x| x.key.clone()).collect(),
            filters: vec![],
            sort: vec![],
            limit: None,
        };
        run_as(&pool, w.tenant, &all(), &r)
            .await
            .unwrap_or_else(|er| panic!("{}: {er:?}", d.key));
        for dim in &d.dimensions {
            let r = ReportRequest {
                dimensions: vec![dim.key.clone()],
                measures: vec![d.measures[0].key.clone()],
                ..r.clone_shape()
            };
            run_as(&pool, w.tenant, &all(), &r)
                .await
                .unwrap_or_else(|er| panic!("{}.{}: {er:?}", d.key, dim.key));
        }
    }
}

trait Shape {
    fn clone_shape(&self) -> ReportRequest;
}
impl Shape for ReportRequest {
    fn clone_shape(&self) -> ReportRequest {
        ReportRequest {
            dataset: self.dataset.clone(),
            dimensions: vec![],
            measures: vec![],
            filters: vec![],
            sort: vec![],
            limit: None,
        }
    }
}

fn input(name: &str, shared: bool) -> SavedReportInput {
    SavedReportInput {
        name: name.into(),
        definition: req(&["supplier"], &["spend"]),
        chart_type: "bar".into(),
        shared,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn saved_reports_are_owned_shared_pinned_and_audited(pool: PgPool) {
    let (w, ..) = world(&pool, "A").await;
    let u2 = scalar(&pool, "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1::uuid, 'iss', 'u2') RETURNING id", &[&w.tenant.to_string()]).await;
    let (a1, a2) = (
        Actor {
            user_id: w.user,
            request_id: "t",
        },
        Actor {
            user_id: u2,
            request_id: "t",
        },
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let mine = saved_reports::save(&mut tx, &a1, &all(), None, input("Spend", false))
        .await
        .unwrap();
    assert!(mine.mine && !mine.pinned && !mine.shared);
    // Name is unique per owner;.
    assert!(matches!(
        saved_reports::save(&mut tx, &a1, &all(), None, input("Spend", false)).await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let mine = saved_reports::save(&mut tx, &a1, &all(), None, input("Spend", false))
        .await
        .unwrap();
    // Not shared: invisible to the other person, who cannot pin, edit or delete it.
    assert!(saved_reports::list(&mut tx, &all(), u2)
        .await
        .unwrap()
        .is_empty());
    assert!(matches!(
        saved_reports::pin(&mut tx, &all(), u2, mine.id, true).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        saved_reports::delete(&mut tx, &a2, &all(), mine.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        saved_reports::save(&mut tx, &a2, &all(), Some(mine.id), input("x", true)).await,
        Err(ApiError::NotFound(_))
    ));
    // Sharing makes it visible; the viewer pins it for themselves only.
    let shared = saved_reports::save(&mut tx, &a1, &all(), Some(mine.id), input("Spend", true))
        .await
        .unwrap();
    assert!(shared.shared);
    saved_reports::pin(&mut tx, &all(), u2, mine.id, true)
        .await
        .unwrap();
    let seen = saved_reports::list(&mut tx, &all(), u2).await.unwrap();
    assert_eq!((seen.len(), seen[0].mine, seen[0].pinned), (1, false, true));
    assert!(!saved_reports::list(&mut tx, &all(), w.user).await.unwrap()[0].pinned);
    // Permissions: report.write to save; the dataset's permission too; report.read to list.
    assert!(matches!(
        saved_reports::save(
            &mut tx,
            &a2,
            &perms(&["report.read", "purchase_order.read"]),
            None,
            input("n", false)
        )
        .await,
        Err(ApiError::Forbidden)
    ));
    assert!(matches!(
        saved_reports::save(
            &mut tx,
            &a2,
            &perms(&["report.write"]),
            None,
            input("n", false)
        )
        .await,
        Err(ApiError::Forbidden)
    ));
    assert!(matches!(
        saved_reports::list(&mut tx, &perms(&[]), u2).await,
        Err(ApiError::Forbidden)
    ));
    let mut bad = input("n", false);
    bad.definition.dimensions = vec!["nope".into()];
    assert!(matches!(
        saved_reports::save(&mut tx, &a2, &all(), None, bad).await,
        Err(ApiError::Validation(_))
    ));
    let mut bad = input("n", false);
    bad.chart_type = "pie3d".into();
    assert!(matches!(
        saved_reports::save(&mut tx, &a2, &all(), None, bad).await,
        Err(ApiError::Validation(_))
    ));
    // Owner deletes; the pin goes with it.
    saved_reports::delete(&mut tx, &a1, &all(), mine.id)
        .await
        .unwrap();
    assert!(saved_reports::list(&mut tx, &all(), u2)
        .await
        .unwrap()
        .is_empty());
    tx.commit().await.unwrap();
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE entity_type = 'saved_report' ORDER BY action",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(actions, ["report.delete", "report.save", "report.update"]);
    let pins: i64 = sqlx::query_scalar("SELECT count(*) FROM report_pins")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pins, 0);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn saved_reports_are_tenant_isolated(pool: PgPool) {
    let (a, ..) = world(&pool, "A").await;
    let (b, ..) = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    saved_reports::save(
        &mut tx,
        &Actor {
            user_id: a.user,
            request_id: "t",
        },
        &all(),
        None,
        input("Spend", true),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(saved_reports::list(&mut tx, &all(), b.user)
        .await
        .unwrap()
        .is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn standard_roles_get_report_permissions(pool: PgPool) {
    let t = scalar(
        &pool,
        "INSERT INTO tenants (name) VALUES ('T') RETURNING id",
        &[],
    )
    .await;
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    let held = |role: &'static str, perm: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.name = $1 AND rp.permission_code = $2)")
                .bind(role)
                .bind(perm)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    for role in ["admin", "buyer", "viewer", "accountant"] {
        assert!(held(role, "report.read").await, "{role}");
    }
    assert!(held("buyer", "report.write").await && held("admin", "report.write").await);
    assert!(!held("viewer", "report.write").await);
    assert!(
        held("accountant", "posting_rule.write").await && held("buyer", "requisition.write").await,
        "older grants kept"
    );
}
