use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_organisation::*;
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

#[sqlx::test(migrations = "../../../database/migrations")]
async fn warehouses_belong_to_own_company_and_are_isolated(pool: PgPool) {
    let ((ta, ua), (tb, ub)) = (world(&pool, "A").await, world(&pool, "B").await);
    let (act_a, act_b) = (
        Actor {
            user_id: ua,
            request_id: "r",
        },
        Actor {
            user_id: ub,
            request_id: "r",
        },
    );

    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    let co_a = create_company(
        &mut tx,
        &act_a,
        NewCompany {
            name: " Acme ".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(co_a.name, "Acme");
    assert!(matches!(
        create_company(&mut tx, &act_a, NewCompany { name: "  ".into() }).await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    let w = create_warehouse(
        &mut tx,
        &act_a,
        NewWarehouse {
            company_id: co_a.id,
            code: " main ".into(),
            name: "Main store".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (w.code.as_str(), w.company_name.as_str(), w.active),
        ("MAIN", "Acme", true)
    );
    assert!(matches!(
        create_warehouse(
            &mut tx,
            &act_a,
            NewWarehouse {
                company_id: co_a.id,
                code: "bad code".into(),
                name: "x".into()
            }
        )
        .await,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    let off = update_warehouse(
        &mut tx,
        &act_a,
        w.id,
        WarehousePatch {
            name: None,
            active: Some(false),
        },
    )
    .await
    .unwrap();
    assert!(!off.active);
    // Audit written with the changes.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action LIKE 'warehouse.%' OR action = 'company.created'").fetch_one(&mut *tx).await.unwrap();
    assert_eq!(n, 3);
    tx.commit().await.unwrap();

    // A duplicate code aborts its own transaction (as in the API, where the request is rolled back).
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    let dup = create_warehouse(
        &mut tx,
        &act_a,
        NewWarehouse {
            company_id: co_a.id,
            code: "MAIN".into(),
            name: "dup".into(),
        },
    )
    .await;
    assert!(matches!(dup, Err(ApiError::Conflict(_))));
    drop(tx);

    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    assert!(list_companies(&mut tx).await.unwrap().is_empty());
    assert!(list_warehouses(&mut tx).await.unwrap().is_empty());
    // B cannot hang a warehouse on A's company, nor edit A's warehouse.
    let r = create_warehouse(
        &mut tx,
        &act_b,
        NewWarehouse {
            company_id: co_a.id,
            code: "X".into(),
            name: "x".into(),
        },
    )
    .await;
    assert!(matches!(
        r,
        Err(ApiError::Validation(_) | ApiError::Invalid { .. })
    ));
    drop(tx); // the failed insert aborted this transaction

    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    let r = update_warehouse(
        &mut tx,
        &act_b,
        w.id,
        WarehousePatch {
            name: Some("x".into()),
            active: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::NotFound(_))));
}
