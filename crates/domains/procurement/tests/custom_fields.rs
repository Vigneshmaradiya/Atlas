mod common;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_master_data::custom_fields::{create_field_def, NewFieldDef};
use atlas_procurement::*;
use common::*;
use serde_json::{json, Map, Value};
use sqlx::PgPool;

fn def(key: &str, kind: &str, required: bool) -> NewFieldDef {
    NewFieldDef {
        entity: "purchase_order".into(),
        key: key.into(),
        label: format!("{key} label"),
        kind: kind.into(),
        required,
        options: if kind == "select" {
            vec!["low".into(), "high".into()]
        } else {
            vec![]
        },
        max_length: None,
        scale: None,
        position: None,
    }
}

fn values(v: Value) -> Option<Map<String, Value>> {
    v.as_object().cloned()
}

fn with(w: &W, ext: Value) -> PurchaseOrderInput {
    PurchaseOrderInput {
        extensions: values(ext),
        ..input(w, vec![line(w.p1, "1", "10")])
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn purchase_order_custom_fields_are_validated_merged_and_frozen_after_the_draft(
    pool: PgPool,
) {
    let w = world(&pool, "A").await;
    let a = actor(&w);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create_field_def(&mut tx, &a, def("ref", "text", true))
        .await
        .unwrap();
    create_field_def(&mut tx, &a, def("priority", "select", false))
        .await
        .unwrap();

    // Required on create, and values are checked against their definitions.
    let r = create(&mut tx, &a, with(&w, json!({}))).await;
    assert!(
        matches!(&r, Err(ApiError::Validation(m)) if m.contains("ref label is required")),
        "{r:?}"
    );
    let r = create(
        &mut tx,
        &a,
        with(&w, json!({ "ref": "X1", "priority": "urgent" })),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))));
    let r = create(&mut tx, &a, with(&w, json!({ "ref": "X1", "nope": "1" }))).await;
    assert!(matches!(&r, Err(ApiError::Validation(m)) if m.contains("unknown custom field")));

    let po = create(
        &mut tx,
        &a,
        with(&w, json!({ "ref": "X1", "priority": "low" })),
    )
    .await
    .unwrap();
    let id = po.header.id;
    assert_eq!(
        po.header.extensions,
        json!({ "ref": "X1", "priority": "low" })
    );

    // An edit merges key by key: priority changes, ref stays; a required value cannot be cleared.
    let po = update_draft(&mut tx, &a, id, with(&w, json!({ "priority": "high" })))
        .await
        .unwrap();
    assert_eq!(
        po.header.extensions,
        json!({ "ref": "X1", "priority": "high" })
    );
    let r = update_draft(&mut tx, &a, id, with(&w, json!({ "ref": null }))).await;
    assert!(
        matches!(&r, Err(ApiError::Validation(m)) if m.contains("cannot be cleared")),
        "{r:?}"
    );
    let po = update_draft(&mut tx, &a, id, with(&w, json!({ "priority": null })))
        .await
        .unwrap();
    assert_eq!(po.header.extensions, json!({ "ref": "X1" }));

    // A field that becomes required later applies to the next edit of an existing draft (ADR 0014), not retroactively.
    create_field_def(&mut tx, &a, def("cost_centre", "text", true))
        .await
        .unwrap();
    assert_eq!(
        get(&mut tx, id).await.unwrap().header.extensions,
        json!({ "ref": "X1" })
    );
    let r = update_draft(&mut tx, &a, id, with(&w, json!({}))).await;
    assert!(
        matches!(&r, Err(ApiError::Validation(m)) if m.contains("cost_centre label is required")),
        "{r:?}"
    );
    update_draft(&mut tx, &a, id, with(&w, json!({ "cost_centre": "C9" })))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Approved: the API refuses an edit, and the database refuses a direct change of the values.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    approve(&mut tx, &approver(&w), id).await.unwrap();
    let r = update_draft(&mut tx, &a, id, with(&w, json!({ "priority": "low" }))).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))));
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = sqlx::query("UPDATE purchase_orders SET extensions = '{}' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "the database froze the values with the draft");
}
