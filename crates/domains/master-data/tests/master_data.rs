use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_master_data::*;
use sqlx::PgPool;
use uuid::Uuid;

struct World {
    tenant: Uuid,
    user: Uuid,
}

async fn world(pool: &PgPool, name: &str) -> World {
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
    World { tenant, user }
}

fn unit(code: &str) -> NewUnit {
    NewUnit {
        code: code.into(),
        name: "Kilogram".into(),
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn create_normalises_audits_and_rejects_duplicates(pool: PgPool) {
    let w = world(&pool, "A").await;
    let actor = Actor {
        user_id: w.user,
        request_id: "r1",
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();

    let kg = create_unit(&mut tx, &actor, unit(" kg ")).await.unwrap();
    assert_eq!(kg.code, "KG");
    let p = create_product(
        &mut tx,
        &actor,
        NewProduct {
            extensions: None,
            sku: " bolt-m8 ".into(),
            name: "  M8 bolt ".into(),
            unit_id: kg.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            p.sku.as_str(),
            p.name.as_str(),
            p.unit_code.as_str(),
            p.active
        ),
        ("BOLT-M8", "M8 bolt", "KG", true)
    );

    // Invalid input is a validation error, before touching the database.
    for sku in ["", "-bad", "has space", &"X".repeat(41)] {
        let r = create_product(
            &mut tx,
            &actor,
            NewProduct {
                extensions: None,
                sku: sku.into(),
                name: "n".into(),
                unit_id: kg.id,
            },
        )
        .await;
        assert!(
            matches!(r, Err(ApiError::Validation(_) | ApiError::Invalid { .. })),
            "sku {sku:?}"
        );
    }
    let r = create_unit(&mut tx, &actor, unit("not valid!")).await;
    assert!(matches!(
        r,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));

    // Audit entries were written in the same transaction.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE request_id = 'r1'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 2);
    tx.commit().await.unwrap();

    // Duplicate SKU (case-insensitively, via normalisation) is a conflict.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_product(
        &mut tx,
        &actor,
        NewProduct {
            extensions: None,
            sku: "Bolt-M8".into(),
            name: "dup".into(),
            unit_id: kg.id,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_are_isolated_and_cannot_cross_reference(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let (act_a, act_b) = (
        Actor {
            user_id: a.user,
            request_id: "r",
        },
        Actor {
            user_id: b.user,
            request_id: "r",
        },
    );

    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let unit_a = create_unit(&mut tx, &act_a, unit("KG")).await.unwrap();
    create_product(
        &mut tx,
        &act_a,
        NewProduct {
            extensions: None,
            sku: "P1".into(),
            name: "one".into(),
            unit_id: unit_a.id,
        },
    )
    .await
    .unwrap();
    // The list searches, filters by active, counts for the tabs, rejects bad input, and gets one by id.
    let pp = |q: Option<&str>, active: Option<bool>, limit: Option<i64>| ProductListParams {
        q: q.map(Into::into),
        active,
        limit,
        ..Default::default()
    };
    let all = list_products(&mut tx, &pp(None, None, None)).await.unwrap();
    assert_eq!(
        (
            all.items.len(),
            all.total,
            all.active_count,
            all.inactive_count
        ),
        (1, 1, 1, 0)
    );
    assert_eq!(
        list_products(&mut tx, &pp(Some("ONE"), None, None))
            .await
            .unwrap()
            .total,
        1
    ); // by name
    assert_eq!(
        list_products(&mut tx, &pp(Some("p1"), Some(false), None))
            .await
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        list_products(&mut tx, &pp(Some("%"), None, None))
            .await
            .unwrap()
            .total,
        0
    ); // literal
    assert!(matches!(
        list_products(&mut tx, &pp(None, None, Some(201))).await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    let bad = ProductListParams {
        sort: Some("sku; DROP TABLE products".into()),
        ..Default::default()
    };
    assert!(matches!(
        list_products(&mut tx, &bad).await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    let pid = all.items[0].id;
    assert_eq!(get_product(&mut tx, pid).await.unwrap().sku, "P1");
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list_units(&mut tx).await.unwrap().is_empty());
    assert_eq!(
        list_products(&mut tx, &ProductListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    assert!(matches!(
        get_product(&mut tx, pid).await,
        Err(ApiError::NotFound(_))
    ));
    // B cannot build a product on A's unit: RLS hides it and the composite FK would refuse it anyway.
    let r = create_product(
        &mut tx,
        &act_b,
        NewProduct {
            extensions: None,
            sku: "P1".into(),
            name: "x".into(),
            unit_id: unit_a.id,
        },
    )
    .await;
    assert!(matches!(
        r,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn update_deactivates_and_missing_is_not_found(pool: PgPool) {
    let w = world(&pool, "A").await;
    let actor = Actor {
        user_id: w.user,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let u = create_unit(&mut tx, &actor, unit("PCS")).await.unwrap();
    let p = create_product(
        &mut tx,
        &actor,
        NewProduct {
            extensions: None,
            sku: "P1".into(),
            name: "one".into(),
            unit_id: u.id,
        },
    )
    .await
    .unwrap();

    let p2 = update_product(
        &mut tx,
        &actor,
        p.id,
        ProductPatch {
            extensions: None,
            name: None,
            active: Some(false),
        },
    )
    .await
    .unwrap();
    assert!(!p2.active);
    assert_eq!(p2.name, "one"); // untouched field kept
    let r = update_product(
        &mut tx,
        &actor,
        Uuid::new_v4(),
        ProductPatch {
            extensions: None,
            name: Some("x".into()),
            active: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::NotFound(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn suppliers_validate_normalise_clear_and_isolate(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let actor = Actor {
        user_id: a.user,
        request_id: "r",
    };
    let new = |code: &str, email: Option<&str>| NewSupplier {
        extensions: None,
        code: code.into(),
        name: " Steel Co ".into(),
        email: email.map(Into::into),
        phone: Some("+91 98765 43210".into()),
    };

    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let s = create_supplier(&mut tx, &actor, new(" sup-1 ", Some(" Sales@Steel.CO.in ")))
        .await
        .unwrap();
    assert_eq!(
        (s.code.as_str(), s.name.as_str(), s.email.as_deref()),
        ("SUP-1", "Steel Co", Some("sales@steel.co.in"))
    );

    for bad in [
        "no-at.example.com",
        "a@b",
        "a b@c.com",
        "@c.com",
        "a@@c.com",
    ] {
        let r = create_supplier(&mut tx, &actor, new("SUP-2", Some(bad))).await;
        assert!(
            matches!(r, Err(ApiError::Validation(_) | ApiError::Invalid { .. })),
            "email {bad:?}"
        );
    }
    // Patch: absent keeps, empty clears, value replaces.
    let kept = update_supplier(
        &mut tx,
        &actor,
        s.id,
        SupplierPatch {
            extensions: None,
            name: Some("Steel Ltd".into()),
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            kept.name.as_str(),
            kept.email.as_deref(),
            kept.phone.as_deref()
        ),
        (
            "Steel Ltd",
            Some("sales@steel.co.in"),
            Some("+91 98765 43210")
        )
    );
    let cleared = update_supplier(
        &mut tx,
        &actor,
        s.id,
        SupplierPatch {
            extensions: None,
            name: None,
            email: Some("".into()),
            phone: Some("12345".into()),
            active: Some(false),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (cleared.email, cleared.phone.as_deref(), cleared.active),
        (None, Some("12345"), false)
    );
    tx.commit().await.unwrap();

    // The list searches, filters by active, counts per state for the tabs, pages and rejects bad input.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let ps = |q: Option<&str>, active: Option<bool>, limit: Option<i64>| SupplierListParams {
        q: q.map(Into::into),
        active,
        limit,
        ..Default::default()
    };
    let all = list_suppliers(&mut tx, &ps(None, None, None))
        .await
        .unwrap();
    assert_eq!((all.items.len(), all.total), (1, 1));
    assert_eq!((all.active_count, all.inactive_count), (0, 1)); // SUP-1 was deactivated above
    let active = list_suppliers(&mut tx, &ps(None, Some(true), None))
        .await
        .unwrap();
    assert_eq!(
        (active.items.len(), active.total, active.inactive_count),
        (0, 0, 1)
    );
    let found = list_suppliers(&mut tx, &ps(Some("steel"), Some(false), None))
        .await
        .unwrap();
    assert_eq!(found.items[0].code, "SUP-1");
    let none = list_suppliers(&mut tx, &ps(Some("%"), None, None))
        .await
        .unwrap();
    assert_eq!(none.total, 0); // `%` is searched literally
    assert!(matches!(
        list_suppliers(&mut tx, &ps(None, None, Some(0))).await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    let bad = SupplierListParams {
        sort: Some("code; DROP TABLE suppliers".into()),
        ..Default::default()
    };
    assert!(matches!(
        list_suppliers(&mut tx, &bad).await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    assert_eq!(get_supplier(&mut tx, s.id).await.unwrap().code, "SUP-1");
    drop(tx);

    // A duplicate code aborts its transaction (as in the API, where the request is rolled back).
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(matches!(
        create_supplier(&mut tx, &actor, new("sup-1", None)).await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);

    // Tenant B sees nothing and cannot update A's supplier.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        list_suppliers(&mut tx, &SupplierListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    assert!(matches!(
        get_supplier(&mut tx, s.id).await,
        Err(ApiError::NotFound(_))
    ));
    let r = update_supplier(
        &mut tx,
        &Actor {
            user_id: b.user,
            request_id: "r",
        },
        s.id,
        SupplierPatch {
            extensions: None,
            name: Some("x".into()),
            email: None,
            phone: None,
            active: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::NotFound(_))));
}
