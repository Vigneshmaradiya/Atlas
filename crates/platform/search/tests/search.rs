use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_search::search;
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
