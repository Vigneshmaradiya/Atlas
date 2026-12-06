use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_master_data::custom_fields::*;
use atlas_master_data::*;
use serde_json::{json, Map, Value};
use sqlx::PgPool;
use uuid::Uuid;

async fn world(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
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
    (tenant, user)
}

fn obj(v: Value) -> Option<Map<String, Value>> {
    v.as_object().cloned()
}

fn def(key: &str, kind: &str) -> NewFieldDef {
    NewFieldDef {
        entity: "supplier".into(),
        key: key.into(),
        label: format!("{key} label"),
        kind: kind.into(),
        required: false,
        options: if kind == "select" {
            vec!["gold".into(), "silver".into()]
        } else {
            vec![]
        },
        max_length: None,
        scale: None,
        position: None,
    }
}

fn supplier(code: &str, ext: Option<Value>) -> NewSupplier {
    NewSupplier {
        extensions: ext.and_then(obj),
        code: code.into(),
        name: "Steel Co".into(),
        email: None,
        phone: None,
    }
}

fn is_422<T: std::fmt::Debug>(r: Result<T, ApiError>) {
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn each_kind_accepts_a_valid_value_and_refuses_an_invalid_one(pool: PgPool) {
    let (t, u) = world(&pool, "A").await;
    let a = Actor {
        user_id: u,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    for (k, kind) in [
        ("note", "text"),
        ("rating", "decimal"),
        ("since", "date"),
        ("preferred", "boolean"),
        ("tier", "select"),
    ] {
        create_field_def(&mut tx, &a, def(k, kind)).await.unwrap();
    }
    let ok = create_supplier(
        &mut tx,
        &a,
        supplier("S1", Some(json!({ "note": " hi ", "rating": "4.50", "since": "2024-02-29", "preferred": true, "tier": "gold" }))),
    )
    .await
    .unwrap();
    assert_eq!(ok.extensions["note"], "hi");
    assert_eq!(ok.extensions["rating"], "4.50");
    // Each of these is refused, and each message names the field by its label.
    for (i, bad) in [
        json!({ "rating": 4.5 }),     // a JSON number, never a decimal
        json!({ "rating": "4.555" }), // more decimal places than the scale allows (default 2)
        json!({ "rating": "abc" }),
        json!({ "since": "2023-02-29" }), // not a real date
        json!({ "since": "29/02/2024" }),
        json!({ "preferred": "yes" }),
        json!({ "tier": "bronze" }),
        json!({ "note": "" }),
        json!({ "note": "x".repeat(201) }),
        json!({ "nope": "x" }), // unknown key
    ]
    .into_iter()
    .enumerate()
    {
        let r = create_supplier(&mut tx, &a, supplier(&format!("B{i}"), Some(bad))).await;
        match r {
            Err(ApiError::Validation(m)) => {
                assert!(m.contains("label") || m.contains("unknown"), "{m}")
            }
            other => panic!("{other:?}"),
        }
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn required_applies_on_create_only_and_updates_merge_key_by_key(pool: PgPool) {
    let (t, u) = world(&pool, "A").await;
    let a = Actor {
        user_id: u,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    // A supplier made before the field existed stays valid.
    let old = create_supplier(&mut tx, &a, supplier("OLD", None))
        .await
        .unwrap();
    let mut d = def("region", "text");
    d.required = true;
    create_field_def(&mut tx, &a, d).await.unwrap();
    create_field_def(&mut tx, &a, def("note", "text"))
        .await
        .unwrap();
    is_422(create_supplier(&mut tx, &a, supplier("NEW", None)).await);
    let ok = create_supplier(
        &mut tx,
        &a,
        supplier("NEW", Some(json!({ "region": "South", "note": "n1" }))),
    )
    .await
    .unwrap();

    // Editing the old one without the required field is fine; changing one key keeps the other.
    update_supplier(
        &mut tx,
        &a,
        old.id,
        SupplierPatch {
            extensions: obj(json!({ "note": "x" })),
            name: None,
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    let up = update_supplier(
        &mut tx,
        &a,
        ok.id,
        SupplierPatch {
            extensions: obj(json!({ "note": "n2" })),
            name: None,
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            up.extensions["region"].as_str(),
            up.extensions["note"].as_str()
        ),
        (Some("South"), Some("n2"))
    );
    // null removes an optional value but a required one cannot be cleared.
    let up = update_supplier(
        &mut tx,
        &a,
        ok.id,
        SupplierPatch {
            extensions: obj(json!({ "note": null })),
            name: None,
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert!(up.extensions.get("note").is_none());
    is_422(
        update_supplier(
            &mut tx,
            &a,
            ok.id,
            SupplierPatch {
                extensions: obj(json!({ "region": null })),
                name: None,
                email: None,
                phone: None,
                active: None,
            },
        )
        .await,
    );
    // Patching other columns leaves extensions alone.
    let up = update_supplier(
        &mut tx,
        &a,
        ok.id,
        SupplierPatch {
            extensions: None,
            name: Some("Renamed".into()),
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(up.extensions["region"], "South");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_deactivated_field_keeps_its_data_but_takes_no_new_values(pool: PgPool) {
    let (t, u) = world(&pool, "A").await;
    let a = Actor {
        user_id: u,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let d = create_field_def(&mut tx, &a, def("note", "text"))
        .await
        .unwrap();
    let s = create_supplier(&mut tx, &a, supplier("S", Some(json!({ "note": "keep" }))))
        .await
        .unwrap();
    update_field_def(
        &mut tx,
        &a,
        d.id,
        FieldDefPatch {
            active: Some(false),
            label: None,
            required: None,
            options: None,
            max_length: None,
            scale: None,
            position: None,
        },
    )
    .await
    .unwrap();
    is_422(
        update_supplier(
            &mut tx,
            &a,
            s.id,
            SupplierPatch {
                extensions: obj(json!({ "note": "new" })),
                name: None,
                email: None,
                phone: None,
                active: None,
            },
        )
        .await,
    );
    let same = update_supplier(
        &mut tx,
        &a,
        s.id,
        SupplierPatch {
            extensions: obj(json!({})),
            name: Some("N".into()),
            email: None,
            phone: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(same.extensions["note"], "keep");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn definitions_are_validated_unique_per_tenant_audited_and_private(pool: PgPool) {
    let (t, u) = world(&pool, "A").await;
    let (t2, u2) = world(&pool, "B").await;
    let a = Actor {
        user_id: u,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let d = create_field_def(&mut tx, &a, def("tier", "select"))
        .await
        .unwrap();
    // Bad definitions.
    for bad in [
        NewFieldDef {
            key: "Bad Key".into(),
            ..def("x", "text")
        },
        NewFieldDef {
            entity: "order".into(),
            ..def("x", "text")
        },
        NewFieldDef {
            kind: "image".into(),
            ..def("x", "text")
        },
        NewFieldDef {
            options: vec![],
            ..def("x", "select")
        },
        NewFieldDef {
            options: vec!["a".into()],
            ..def("x", "text")
        },
        NewFieldDef {
            scale: Some(2),
            ..def("x", "text")
        },
        NewFieldDef {
            label: " ".into(),
            ..def("x", "text")
        },
    ] {
        is_422(create_field_def(&mut tx, &a, bad).await);
    }
    // A duplicate key aborts its transaction, as in a real request, so it gets one of its own.
    tx.commit().await.unwrap();
    let mut dup = begin_tenant(&pool, t).await.unwrap();
    assert!(matches!(
        create_field_def(&mut dup, &a, def("tier", "text")).await,
        Err(ApiError::Conflict(_))
    ));
    drop(dup);
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    // An option that a record uses cannot be removed.
    create_supplier(&mut tx, &a, supplier("S", Some(json!({ "tier": "gold" }))))
        .await
        .unwrap();
    let r = update_field_def(
        &mut tx,
        &a,
        d.id,
        FieldDefPatch {
            options: Some(vec!["silver".into()]),
            label: None,
            required: None,
            max_length: None,
            scale: None,
            position: None,
            active: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    update_field_def(
        &mut tx,
        &a,
        d.id,
        FieldDefPatch {
            options: Some(vec!["gold".into(), "silver".into(), "bronze".into()]),
            label: Some("Tier".into()),
            required: None,
            max_length: None,
            scale: None,
            position: None,
            active: None,
        },
    )
    .await
    .unwrap();
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE entity_type = 'custom_field' ORDER BY created_at",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(actions, ["custom_field.created", "custom_field.updated"]);
    tx.commit().await.unwrap();

    // Another organisation sees none of it, may reuse the key, and cannot edit ours.
    let mut other = begin_tenant(&pool, t2).await.unwrap();
    assert!(list_field_defs(&mut other, "supplier")
        .await
        .unwrap()
        .is_empty());
    let b = Actor {
        user_id: u2,
        request_id: "r",
    };
    create_field_def(&mut other, &b, def("tier", "text"))
        .await
        .unwrap();
    let r = update_field_def(
        &mut other,
        &b,
        d.id,
        FieldDefPatch {
            label: Some("x".into()),
            required: None,
            options: None,
            max_length: None,
            scale: None,
            position: None,
            active: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::NotFound(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn products_carry_extensions_too_and_unknown_fields_are_refused(pool: PgPool) {
    let (t, u) = world(&pool, "A").await;
    let a = Actor {
        user_id: u,
        request_id: "r",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let kg = create_unit(
        &mut tx,
        &a,
        NewUnit {
            code: "KG".into(),
            name: "Kilogram".into(),
        },
    )
    .await
    .unwrap();
    create_field_def(
        &mut tx,
        &a,
        NewFieldDef {
            entity: "product".into(),
            ..def("grade", "text")
        },
    )
    .await
    .unwrap();
    let p = create_product(
        &mut tx,
        &a,
        NewProduct {
            extensions: obj(json!({ "grade": "A" })),
            sku: "P1".into(),
            name: "Bolt".into(),
            unit_id: kg.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(p.extensions["grade"], "A");
    // A supplier field key is not a product field.
    is_422(
        create_product(
            &mut tx,
            &a,
            NewProduct {
                extensions: obj(json!({ "rating": "1" })),
                sku: "P2".into(),
                name: "Nut".into(),
                unit_id: kg.id,
            },
        )
        .await,
    );
    let up = update_product(
        &mut tx,
        &a,
        p.id,
        ProductPatch {
            extensions: obj(json!({ "grade": "B" })),
            name: None,
            active: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(up.extensions["grade"], "B");
}
