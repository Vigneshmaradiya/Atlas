use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_onboarding::{invitations, setup};
use sqlx::PgPool;
use uuid::Uuid;

struct World {
    tenant: Uuid,
    admin: Uuid,
    viewer: Uuid,
}

/// A tenant with the standard roles and one administrator, and no company (a brand-new organisation).
async fn world(pool: &PgPool, name: &str) -> World {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    let role = |n: &'static str| {
        let p = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM roles WHERE tenant_id = $1 AND name = $2")
                .bind(tenant)
                .bind(n)
                .fetch_one(&p)
                .await
                .unwrap()
        }
    };
    let admin: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', $2, $3) RETURNING id")
        .bind(tenant)
        .bind(format!("{name}-admin"))
        .bind(format!("admin@{name}.test"))
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(tenant)
        .bind(admin)
        .bind(role("admin").await)
        .execute(pool)
        .await
        .unwrap();
    World {
        tenant,
        admin,
        viewer: role("viewer").await,
    }
}

fn actor(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "r",
    }
}

fn input(pack: &str) -> setup::SetupInput {
    setup::SetupInput {
        organisation_name: "Acme Ltd".into(),
        country: "gb".into(),
        currency: "gbp".into(),
        fiscal_year_start_month: 4,
        industry_pack: pack.into(),
    }
}

async fn count(pool: &PgPool, tenant: Uuid, table: &'static str) -> i64 {
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let sql: &'static str = match table {
        "companies" => "SELECT count(*) FROM companies",
        "accounts" => "SELECT count(*) FROM accounts",
        "fiscal_periods" => "SELECT count(*) FROM fiscal_periods",
        "units_of_measure" => "SELECT count(*) FROM units_of_measure",
        "warehouses" => "SELECT count(*) FROM warehouses",
        "tenant_setup" => "SELECT count(*) FROM tenant_setup",
        _ => "SELECT count(*) FROM audit_logs",
    };
    sqlx::query_scalar(sql).fetch_one(&mut *tx).await.unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn apply_builds_the_pack_once_and_repeating_changes_nothing(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let first = setup::apply(&mut tx, &actor(w.admin), input("trading"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(first.applied);
    assert_eq!(
        (
            first.setup.country.as_str(),
            first.setup.currency.as_str(),
            first.setup.pack_version
        ),
        ("GB", "GBP", 1)
    );

    let before = [
        count(&pool, w.tenant, "companies").await,
        count(&pool, w.tenant, "accounts").await,
        count(&pool, w.tenant, "fiscal_periods").await,
        count(&pool, w.tenant, "units_of_measure").await,
        count(&pool, w.tenant, "warehouses").await,
        count(&pool, w.tenant, "audit_log").await,
    ];
    assert_eq!(before[0], 1);
    assert!(before[1] > 0);
    assert_eq!(&before[2..5], &[12, 3, 1]);

    // Again, even asking for another pack: nothing is added and the first result comes back.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let again = setup::apply(&mut tx, &actor(w.admin), input("services"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!again.applied);
    assert_eq!(again.setup.industry_pack, "trading");
    let after = [
        count(&pool, w.tenant, "companies").await,
        count(&pool, w.tenant, "accounts").await,
        count(&pool, w.tenant, "fiscal_periods").await,
        count(&pool, w.tenant, "units_of_measure").await,
        count(&pool, w.tenant, "warehouses").await,
        count(&pool, w.tenant, "audit_log").await,
    ];
    assert_eq!(before, after);
    assert_eq!(count(&pool, w.tenant, "tenant_setup").await, 1);

    // Trading leaves manufacturing and controlling off.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let on: Vec<String> = atlas_administration::list_modules(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| m.id)
        .collect();
    assert!(
        !on.contains(&"manufacturing".to_string())
            && !on.contains(&"controlling".to_string())
            && on.contains(&"sales".to_string())
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_apply_leaves_nothing_and_an_existing_company_refuses(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let bad = setup::apply(&mut tx, &actor(w.admin), input("nope")).await;
    assert!(matches!(bad, Err(ApiError::Validation(_))));
    drop(tx);

    // Services pack: modules switched off dependents-first without a dependency error, and no warehouse.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    setup::apply(&mut tx, &actor(w.admin), input("services"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&pool, w.tenant, "warehouses").await, 0);

    // An organisation with a company but no setup record is not "new".
    let other = world(&pool, "B").await;
    sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Old')")
        .bind(other.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(matches!(
        setup::apply(&mut tx, &actor(other.admin), input("trading")).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_checklist_follows_real_data(pool: PgPool) {
    let w = world(&pool, "A").await;
    let done =
        |s: &setup::SetupStatus, k: &str| s.items.iter().find(|i| i.key == k).map(|i| i.done);

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let s = setup::status(&mut tx).await.unwrap();
    assert!(s.needs_company && !s.applied && !s.complete);
    assert_eq!(done(&s, "company"), Some(false));

    setup::apply(&mut tx, &actor(w.admin), input("trading"))
        .await
        .unwrap();
    let s = setup::status(&mut tx).await.unwrap();
    assert!(!s.needs_company && s.applied && !s.complete);
    assert_eq!(
        [done(&s, "company"), done(&s, "chart"), done(&s, "period")],
        [Some(true); 3]
    );
    assert_eq!(
        [
            done(&s, "users"),
            done(&s, "products"),
            done(&s, "opening_stock"),
            done(&s, "first_document")
        ],
        [Some(false); 4]
    );

    let unit = atlas_master_data::list_units(&mut tx)
        .await
        .unwrap()
        .remove(0)
        .id;
    atlas_master_data::create_product(
        &mut tx,
        &actor(w.admin),
        atlas_master_data::NewProduct {
            sku: "A-1".into(),
            name: "Widget".into(),
            unit_id: unit,
            extensions: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        done(&setup::status(&mut tx).await.unwrap(), "products"),
        Some(true)
    );
    drop(tx);

    // Services has no stock, so the opening stock item is not asked for.
    let b = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    setup::apply(&mut tx, &actor(b.admin), input("services"))
        .await
        .unwrap();
    assert_eq!(
        done(&setup::status(&mut tx).await.unwrap(), "opening_stock"),
        None
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn invitation_lifecycle_expiry_revoke_accept(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let issued = invitations::create(&mut tx, &actor(w.admin), " New@A.test ", w.viewer)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Only one open invitation per email (a failed statement aborts its transaction, so use a fresh one).
    let mut dup = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        invitations::create(&mut dup, &actor(w.admin), "new@a.test", w.viewer).await,
        Err(ApiError::Conflict(_))
    ));
    drop(dup);
    assert_eq!(
        (
            issued.invitation.email.as_str(),
            issued.invitation.status.as_str()
        ),
        ("new@a.test", "pending")
    );
    let stored: String = sqlx::query_scalar("SELECT token_hash FROM invitations WHERE id = $1")
        .bind(issued.invitation.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(stored, issued.token);
    assert!(invitations::find_open(&pool, &issued.token)
        .await
        .unwrap()
        .is_some());
    assert!(invitations::find_open(&pool, "wrong")
        .await
        .unwrap()
        .is_none());

    // Expired: the link stops working, status says so, resend revives it with a new token.
    sqlx::query("UPDATE invitations SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(issued.invitation.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(invitations::find_open(&pool, &issued.token)
        .await
        .unwrap()
        .is_none());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        invitations::list(&mut tx).await.unwrap()[0].status,
        "expired"
    );
    let resent = invitations::resend(&mut tx, &actor(w.admin), issued.invitation.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(resent.invitation.status, "pending");
    assert_ne!(resent.token, issued.token);
    assert!(invitations::find_open(&pool, &issued.token)
        .await
        .unwrap()
        .is_none());
    let open = invitations::find_open(&pool, &resent.token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            open.tenant_id,
            open.email.as_str(),
            open.organisation.as_str()
        ),
        (w.tenant, "new@a.test", "A")
    );

    // Accept creates the user with the invited role; a second accept is refused.
    let mut tx = begin_tenant(&pool, open.tenant_id).await.unwrap();
    let user = invitations::accept(&mut tx, &open, "r", "iss", "sub-new", "Nina New")
        .await
        .unwrap();
    assert!(matches!(
        invitations::accept(&mut tx, &open, "r", "iss", "sub-x", "Nina").await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert_eq!(
        (user.email.as_deref(), user.roles.as_slice()),
        (Some("new@a.test"), &["viewer".to_string()][..])
    );
    assert!(invitations::find_open(&pool, &resent.token)
        .await
        .unwrap()
        .is_none());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        invitations::resend(&mut tx, &actor(w.admin), issued.invitation.id).await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action LIKE 'invitation.%' AND entity_id = $1",
    )
    .bind(issued.invitation.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 3); // created, resent, accepted

    // Revoke stops a pending invitation, and a revoked one cannot be resent.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let second = invitations::create(&mut tx, &actor(w.admin), "two@a.test", w.viewer)
        .await
        .unwrap();
    let revoked = invitations::revoke(&mut tx, &actor(w.admin), second.invitation.id)
        .await
        .unwrap();
    assert_eq!(revoked.status, "revoked");
    assert!(matches!(
        invitations::resend(&mut tx, &actor(w.admin), second.invitation.id).await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert!(invitations::find_open(&pool, &second.token)
        .await
        .unwrap()
        .is_none());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn invitations_are_private_to_their_organisation(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let issued = invitations::create(&mut tx, &actor(a.admin), "x@a.test", a.viewer)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(invitations::list(&mut tx).await.unwrap().is_empty());
    assert!(matches!(
        invitations::revoke(&mut tx, &actor(b.admin), issued.invitation.id).await,
        Err(ApiError::NotFound(_))
    ));
    // Another organisation's role cannot be used for an invitation either.
    assert!(
        invitations::create(&mut tx, &actor(b.admin), "y@b.test", a.viewer)
            .await
            .is_err()
    );
}
