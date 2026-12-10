use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_master_data::imports::*;
use atlas_master_data::{create_unit, NewUnit};
use sqlx::PgPool;
use std::collections::BTreeMap;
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
        "INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', $2, $2 || '@b.co') RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    World { tenant, user }
}

fn act(w: &World) -> Actor<'static> {
    Actor {
        user_id: w.user,
        request_id: "t",
    }
}

fn req(rows: &[&[(&str, &str)]], skip: bool) -> ImportRequest {
    ImportRequest {
        rows: rows
            .iter()
            .map(|r| {
                r.iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect::<BTreeMap<_, _>>()
            })
            .collect(),
        skip_existing: skip,
    }
}

async fn count(pool: &PgPool, tenant: Uuid, table: &'static str) -> i64 {
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

const GOOD: &[(&str, &str)] = &[("code", "s1"), ("name", "Acme"), ("email", "x@acme.io")];
const BAD_EMAIL: &[(&str, &str)] = &[("code", "s2"), ("name", "Bad"), ("email", "nope")];

#[sqlx::test(migrations = "../../../database/migrations")]
async fn validate_reports_row_errors_and_writes_nothing(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = validate(
        &mut tx,
        &act(&w),
        Entity::Suppliers,
        &req(&[GOOD, BAD_EMAIL, GOOD], false),
    )
    .await
    .unwrap();
    assert_eq!((r.total, r.created, r.committed), (3, 1, false));
    assert_eq!(r.issues.len(), 2);
    assert_eq!((r.issues[0].row, r.issues[0].kind), (2, "error"));
    assert_eq!((r.issues[1].row, r.issues[1].kind), (3, "conflict"));
    tx.rollback().await.unwrap();
    assert_eq!(count(&pool, w.tenant, "suppliers").await, 0);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn one_bad_row_rolls_back_everything(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = commit(
        &mut tx,
        &act(&w),
        Entity::Suppliers,
        &req(&[GOOD, BAD_EMAIL], false),
    )
    .await
    .unwrap();
    assert!(!r.committed && r.issues.len() == 1);
    tx.rollback().await.unwrap();
    assert_eq!(count(&pool, w.tenant, "suppliers").await, 0);
    assert_eq!(count(&pool, w.tenant, "audit_logs").await, 0);

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    record_rejected(
        &mut tx,
        &act(&w),
        Entity::Suppliers,
        &req(&[GOOD], false),
        &r,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let h = {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        history(&mut tx).await.unwrap()
    };
    assert_eq!((h[0].status.as_str(), h[0].created_rows), ("rejected", 0));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn commit_writes_all_audits_once_and_skip_existing_works(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = commit(&mut tx, &act(&w), Entity::Suppliers, &req(&[GOOD], false))
        .await
        .unwrap();
    assert!(r.committed);
    tx.commit().await.unwrap();

    // Existing code: a conflict unless skipping.
    let two: &[(&str, &str)] = &[("code", "S9"), ("name", "New")];
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = commit(
        &mut tx,
        &act(&w),
        Entity::Suppliers,
        &req(&[GOOD, two], false),
    )
    .await
    .unwrap();
    assert!(!r.committed && r.issues[0].kind == "conflict");
    tx.rollback().await.unwrap();

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = commit(
        &mut tx,
        &act(&w),
        Entity::Suppliers,
        &req(&[GOOD, two], true),
    )
    .await
    .unwrap();
    assert_eq!((r.committed, r.created, r.skipped), (true, 1, 1));
    tx.commit().await.unwrap();
    assert_eq!(count(&pool, w.tenant, "suppliers").await, 2);
    assert_eq!(
        count(
            &pool,
            w.tenant,
            "audit_logs WHERE action = 'import.completed'"
        )
        .await,
        2
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let h = history(&mut tx).await.unwrap();
    assert_eq!((h.len(), h[0].created_rows, h[0].skipped_rows), (2, 1, 1));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn products_and_conversions_resolve_units_by_code(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for c in ["PCS", "BOX"] {
        create_unit(
            &mut tx,
            &act(&w),
            NewUnit {
                code: c.into(),
                name: c.into(),
            },
        )
        .await
        .unwrap();
    }
    let p: &[(&str, &str)] = &[("sku", "b1"), ("name", "Bolt"), ("unit_code", "pcs")];
    let p2: &[(&str, &str)] = &[("sku", "b2"), ("name", "Nut"), ("unit_code", "zzz")];
    let r = validate(&mut tx, &act(&w), Entity::Products, &req(&[p, p2], false))
        .await
        .unwrap();
    assert_eq!((r.created, r.issues.len()), (1, 1));
    assert!(r.issues[0].message.contains("unknown unit"));
    let cv: &[(&str, &str)] = &[
        ("from_unit_code", "box"),
        ("to_unit_code", "pcs"),
        ("factor", "12"),
    ];
    let r = commit(
        &mut tx,
        &act(&w),
        Entity::UnitConversions,
        &req(&[cv], false),
    )
    .await
    .unwrap();
    assert!(r.committed);
    let r = validate(
        &mut tx,
        &act(&w),
        Entity::UnitConversions,
        &req(&[cv], false),
    )
    .await
    .unwrap();
    assert_eq!(r.issues[0].kind, "conflict");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cap_and_empty_file_are_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let big = ImportRequest {
        rows: vec![BTreeMap::new(); MAX_ROWS + 1],
        skip_existing: false,
    };
    assert!(validate(&mut tx, &act(&w), Entity::Customers, &big)
        .await
        .is_err());
    assert!(
        validate(&mut tx, &act(&w), Entity::Customers, &req(&[], false))
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn imports_are_tenant_isolated_and_only_admin_gets_the_permission(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    commit(
        &mut tx,
        &act(&a),
        Entity::Customers,
        &req(&[&[("code", "c1"), ("name", "Cu")]], false),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(history(&mut tx).await.unwrap().is_empty());
    drop(tx);
    assert_eq!(count(&pool, b.tenant, "customers").await, 0);

    // Standard roles for a fresh tenant: admin has import.run, viewer and buyer do not.
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(a.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let who: Vec<String> = sqlx::query_scalar(
        "SELECT r.name FROM role_permissions p JOIN roles r ON r.id = p.role_id
         WHERE p.tenant_id = $1 AND p.permission_code = 'import.run' ORDER BY 1",
    )
    .bind(a.tenant)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(who, ["admin"]);
    assert_eq!(
        Entity::parse("products").unwrap().permission(),
        "product.write"
    );
}
