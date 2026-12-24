use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_search::search as search_as;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

fn perms(codes: &[&str]) -> HashSet<String> {
    codes.iter().map(|c| (*c).to_string()).collect()
}

async fn tenant(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Suppliers, customers and products that all contain "bolt", plus a literal "50%" product.
async fn data(pool: &PgPool, t: Uuid, suppliers: usize) {
    for i in 0..suppliers {
        sqlx::query("INSERT INTO suppliers (tenant_id, code, name) VALUES ($1, $2, $3)")
            .bind(t)
            .bind(format!("S{i}"))
            .bind(format!("Bolt Supply {i}"))
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("INSERT INTO customers (tenant_id, code, name) VALUES ($1, 'C1', 'Bolt Buyer')")
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    let unit: Uuid = sqlx::query_scalar("INSERT INTO units_of_measure (tenant_id, code, name) VALUES ($1, 'EA', 'Each') RETURNING id")
        .bind(t)
        .fetch_one(pool)
        .await
        .unwrap();
    for (sku, name) in [("BOLT-1", "Bolt M8"), ("PCT", "Discount 50% off")] {
        sqlx::query("INSERT INTO products (tenant_id, sku, name, uom_id) VALUES ($1, $2, $3, $4)")
            .bind(t)
            .bind(sku)
            .bind(name)
            .bind(unit)
            .execute(pool)
            .await
            .unwrap();
    }
}

/// Every kind except saved reports ignores who is asking.
async fn search(
    c: &mut sqlx::PgConnection,
    p: &HashSet<String>,
    q: &str,
) -> Result<atlas_search::Results, ApiError> {
    search_as(c, p, Uuid::nil(), q).await
}

fn kinds(r: &atlas_search::Results) -> Vec<&str> {
    r.groups.iter().map(|g| g.kind.as_str()).collect()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_kinds_the_caller_may_read_are_searched_at_most_five_each(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    data(&pool, t, 7).await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();

    let all = search(
        &mut tx,
        &perms(&["supplier.read", "customer.read", "product.read"]),
        "bolt",
    )
    .await
    .unwrap();
    assert_eq!(kinds(&all), ["supplier", "customer", "product"]);
    assert_eq!(all.groups[0].hits.len(), 5, "capped per kind");

    let only_products = search(&mut tx, &perms(&["product.read"]), "bolt")
        .await
        .unwrap();
    assert_eq!(kinds(&only_products), ["product"]);
    // Every kind's query runs (a misspelt column would fail here), even over tables with no rows.
    let everything = perms(&[
        "supplier.read",
        "customer.read",
        "product.read",
        "purchase_order.read",
        "requisition.read",
        "sales_order.read",
        "quotation.read",
        "delivery.read",
        "finance.read",
        "production_order.read",
        "customer_invoice.read",
        "partner.read",
        "stock.read",
        "bom.read",
        "warehouse.read",
        "cost_centre.read",
        "tax_code.read",
        "company.read",
        "user.read",
        "role.read",
        "custom_field.write",
        "webhook.manage",
    ]);
    assert!(search(&mut tx, &everything, "zzz")
        .await
        .unwrap()
        .groups
        .is_empty());
    // Permissions for documents the data does not hold, or none at all, leak nothing.
    let none = search(&mut tx, &perms(&["purchase_order.write"]), "bolt")
        .await
        .unwrap();
    assert!(none.groups.is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn wildcards_are_literal_input_is_bounded_and_tenants_are_isolated(pool: PgPool) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    data(&pool, a, 1).await;
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    let p = perms(&["product.read"]);

    let pct = search(&mut tx, &p, "50%").await.unwrap();
    assert_eq!(
        pct.groups[0].hits.len(),
        1,
        "% matches itself, not everything"
    );
    let under = search(&mut tx, &p, "b_lt").await.unwrap();
    assert!(
        under.groups.is_empty(),
        "_ is not a single-character wildcard"
    );

    assert!(matches!(
        search(&mut tx, &p, "b").await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        search(&mut tx, &p, &"x".repeat(81)).await,
        Err(ApiError::Validation(_))
    ));

    let mut other = begin_tenant(&pool, b).await.unwrap();
    assert!(search(&mut other, &p, "bolt")
        .await
        .unwrap()
        .groups
        .is_empty());
}

/// Administration records: people, roles, warehouses, webhooks and custom fields, each behind its own permission.
async fn admin_data(pool: &PgPool, t: Uuid, tag: &str) {
    let company: Uuid =
        sqlx::query_scalar("INSERT INTO companies (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(t)
            .bind(format!("{tag} Holding"))
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES ($1, $2, $3, $4)",
    )
    .bind(t)
    .bind(company)
    .bind(format!("{}-WH", tag.to_uppercase()))
    .bind(format!("{tag} depot"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, 'i-' || $1::text, $2, $3, $4)")
        .bind(t)
        .bind(format!("sub-{tag}-{t}"))
        .bind(format!("{}@example.test", tag.to_lowercase()))
        .bind(format!("{tag} Quill"))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO roles (tenant_id, name) VALUES ($1, $2)")
        .bind(t)
        .bind(format!("{tag} approver"))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO custom_field_definitions (tenant_id, entity, key, label, kind) VALUES ($1, 'supplier', 'tier', $2, 'text')")
        .bind(t)
        .bind(format!("{tag} tier"))
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO webhook_endpoints (tenant_id, url, description, event_types, secret, created_by) SELECT $1, $2, NULL, ARRAY['purchase_order.approved'], 's3cret', id FROM users WHERE tenant_id = $1 LIMIT 1")
        .bind(t)
        .bind(format!("https://hooks.example.test/{tag}?token=SECRETTOKEN"))
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn administration_records_need_their_own_permission_and_stay_in_their_tenant(pool: PgPool) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    admin_data(&pool, a, "Zed").await;
    admin_data(&pool, b, "Zed").await; // same names in another organisation
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    let all = perms(&[
        "user.read",
        "role.read",
        "warehouse.read",
        "company.read",
        "custom_field.write",
        "webhook.manage",
    ]);

    let r = search(&mut tx, &all, "zed").await.unwrap();
    assert_eq!(
        kinds(&r),
        [
            "warehouse",
            "company",
            "user",
            "role",
            "custom_field",
            "webhook"
        ]
    );
    assert!(
        r.groups.iter().all(|g| g.hits.len() == 1),
        "the other organisation's twins are not found"
    );
    let user = &r.groups[2].hits[0];
    assert_eq!(
        (
            user.label.as_str(),
            user.hint.as_deref(),
            user.link.as_str()
        ),
        ("Zed Quill", Some("zed@example.test"), "/users")
    );
    // A webhook is found by its address without the query string, and the token never reaches the answer.
    assert!(search(&mut tx, &all, "SECRETTOKEN")
        .await
        .unwrap()
        .groups
        .is_empty());
    let hook = &r.groups[5].hits[0];
    assert_eq!(hook.label, "https://hooks.example.test/Zed");
    assert!(!format!("{r:?}").contains("SECRETTOKEN") && !format!("{r:?}").contains("s3cret"));

    // Without the permission a kind is not queried: reading products does not reveal people or webhooks.
    for (code, kind) in [
        ("user.read", "user"),
        ("role.read", "role"),
        ("webhook.manage", "webhook"),
        ("custom_field.write", "custom_field"),
    ] {
        let only = search(&mut tx, &perms(&[code]), "zed").await.unwrap();
        assert_eq!(kinds(&only), [kind]);
    }
    assert!(
        search(&mut tx, &perms(&["product.read", "supplier.read"]), "zed")
            .await
            .unwrap()
            .groups
            .is_empty()
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_customer_invoice_is_found_by_number_or_customer_and_only_with_its_permission(
    pool: PgPool,
) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    for t in [a, b] {
        admin_data(&pool, t, "Inv").await; // a company, a warehouse and a person
        let ids: (Uuid, Uuid, Uuid) = sqlx::query_as(
            "SELECT (SELECT id FROM companies WHERE tenant_id = $1), (SELECT id FROM warehouses WHERE tenant_id = $1), (SELECT id FROM users WHERE tenant_id = $1)",
        )
        .bind(t)
        .fetch_one(&pool)
        .await
        .unwrap();
        let customer: Uuid = sqlx::query_scalar("INSERT INTO customers (tenant_id, code, name) VALUES ($1, 'C9', 'Globe Trading') RETURNING id")
            .bind(t)
            .fetch_one(&pool)
            .await
            .unwrap();
        let order: Uuid = sqlx::query_scalar(
            "INSERT INTO sales_orders (tenant_id, number, company_id, customer_id, warehouse_id, created_by) VALUES ($1, 'SO-1', $2, $3, $4, $5) RETURNING id",
        )
        .bind(t)
        .bind(ids.0)
        .bind(customer)
        .bind(ids.1)
        .bind(ids.2)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO customer_invoices (tenant_id, company_id, number, customer_id, sales_order_id, invoice_date, due_date, currency, subtotal, tax_total, total, created_by)
             VALUES ($1, $2, 'CI-000042', $3, $4, CURRENT_DATE, CURRENT_DATE, 'EUR', 1, 0, 1, $5)",
        )
        .bind(t)
        .bind(ids.0)
        .bind(customer)
        .bind(order)
        .bind(ids.2)
        .execute(&pool)
        .await
        .unwrap();
    }
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    for q in ["CI-000042", "ci-0000", "globe trad"] {
        let r = search(&mut tx, &perms(&["customer_invoice.read"]), q)
            .await
            .unwrap();
        assert_eq!(kinds(&r), ["customer_invoice"], "{q}");
        assert_eq!(
            r.groups[0].hits.len(),
            1,
            "{q}: the other organisation's invoice is not found"
        );
        let hit = &r.groups[0].hits[0];
        assert_eq!(
            (hit.label.as_str(), hit.hint.as_deref()),
            ("CI-000042", Some("Globe Trading · draft"))
        );
        assert!(hit.link.starts_with("/customer-invoices/"));
    }
    // finance.read opens journals and supplier invoices, not customer invoices; sales reading does not either.
    for code in ["finance.read", "sales_order.read", "customer.read"] {
        let r = search(&mut tx, &perms(&[code]), "CI-000042").await.unwrap();
        assert!(
            r.groups.iter().all(|g| g.kind != "customer_invoice"),
            "{code}"
        );
    }
}

async fn user(pool: &PgPool, t: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'i-' || $1::text, $2, $3) RETURNING id")
        .bind(t)
        .bind(format!("sub-{tag}-{t}"))
        .bind(format!("{tag}@example.test"))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn saved_reports_are_found_only_when_owned_or_shared_with_report_read_and_stay_in_their_tenant(
    pool: PgPool,
) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    let (ann, bob, other) = (
        user(&pool, a, "ann").await,
        user(&pool, a, "bob").await,
        user(&pool, b, "cy").await,
    );
    for (t, owner, name, shared) in [
        (a, ann, "Margin mine", false),
        (a, ann, "Margin shared", true),
        (a, bob, "Margin bobs private", false),
        (b, other, "Margin elsewhere", true),
    ] {
        sqlx::query("INSERT INTO saved_reports (tenant_id, owner_id, name, dataset, definition, shared) VALUES ($1, $2, $3, 'sales', '{}', $4)")
            .bind(t).bind(owner).bind(name).bind(shared)
            .execute(&pool).await.unwrap();
    }
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    let r = search_as(&mut tx, &perms(&["report.read"]), ann, "margin")
        .await
        .unwrap();
    assert_eq!(kinds(&r), ["report"]);
    let mut names: Vec<_> = r.groups[0].hits.iter().map(|h| h.label.as_str()).collect();
    names.sort();
    assert_eq!(
        names,
        ["Margin mine", "Margin shared"],
        "own and shared; not another person's private or another tenant's"
    );
    let id: Uuid = sqlx::query_scalar("SELECT id FROM saved_reports WHERE name = 'Margin shared'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let hit = r.groups[0].hits.iter().find(|h| h.id == id).unwrap();
    assert_eq!(hit.link, format!("/reports?open={id}"));
    let as_bob = search_as(&mut tx, &perms(&["report.read"]), bob, "margin")
        .await
        .unwrap();
    assert_eq!(
        as_bob.groups[0].hits.len(),
        2,
        "bob: his private one and the shared one"
    );
    assert!(
        search_as(&mut tx, &perms(&["product.read"]), ann, "margin")
            .await
            .unwrap()
            .groups
            .is_empty(),
        "no report.read, no reports"
    );
}
