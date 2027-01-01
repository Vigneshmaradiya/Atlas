use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_onboarding::organisation::{self as org, SettingsPatch};
use sqlx::PgPool;
use uuid::Uuid;

struct World {
    tenant: Uuid,
    admin: Uuid,
    viewer: Uuid,
    admin_role: Uuid,
}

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
    let admin_role = role("admin").await;
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(tenant)
        .bind(admin)
        .bind(admin_role)
        .execute(pool)
        .await
        .unwrap();
    World {
        tenant,
        admin,
        viewer: role("viewer").await,
        admin_role,
    }
}

fn actor(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "rid-test",
    }
}

fn patch() -> SettingsPatch {
    SettingsPatch {
        name: None,
        slug: None,
        join_policy: None,
        join_role_id: None,
        allowed_email_domains: None,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn settings_enforce_slug_rules_and_joining_rules(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    let b = world(&pool, "Beta").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let act = actor(a.admin);

    let s = org::update(
        &mut tx,
        &act,
        SettingsPatch {
            slug: Some(" Acme-HQ ".into()),
            ..patch()
        },
        false,
    )
    .await
    .unwrap();
    assert_eq!(s.slug.as_deref(), Some("acme-hq"));
    for bad in ["www", "ab", "has space", "-x-"] {
        let r = org::update(
            &mut tx,
            &act,
            SettingsPatch {
                slug: Some(bad.into()),
                ..patch()
            },
            false,
        )
        .await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{bad}");
    }
    // `auto` is refused while email cannot be verified; `request` needs domains and a harmless role.
    let auto = SettingsPatch {
        join_policy: Some("auto".into()),
        allowed_email_domains: Some(vec!["acme.com".into()]),
        join_role_id: Some(a.viewer),
        ..patch()
    };
    assert!(
        matches!(org::update(&mut tx, &act, auto, false).await, Err(ApiError::Validation(m)) if m.contains("verification"))
    );
    let no_domain = SettingsPatch {
        join_policy: Some("request".into()),
        join_role_id: Some(a.viewer),
        ..patch()
    };
    assert!(matches!(
        org::update(&mut tx, &act, no_domain, false).await,
        Err(ApiError::Validation(_))
    ));
    let powerful = SettingsPatch {
        join_policy: Some("request".into()),
        allowed_email_domains: Some(vec!["acme.com".into()]),
        join_role_id: Some(a.admin_role),
        ..patch()
    };
    assert!(matches!(
        org::update(&mut tx, &act, powerful, false).await,
        Err(ApiError::Validation(_))
    ));
    let foreign_role = SettingsPatch {
        join_policy: Some("request".into()),
        allowed_email_domains: Some(vec!["acme.com".into()]),
        join_role_id: Some(b.viewer),
        ..patch()
    };
    assert!(
        org::update(&mut tx, &act, foreign_role, false)
            .await
            .is_err(),
        "another organisation's role must not be usable"
    );
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let ok = SettingsPatch {
        join_policy: Some("request".into()),
        allowed_email_domains: Some(vec![
            "@Acme.com".into(),
            "acme.com".into(),
            "acme.co.uk".into(),
        ]),
        join_role_id: Some(a.viewer),
        ..patch()
    };
    let s = org::update(&mut tx, &act, ok, false).await.unwrap();
    assert_eq!(
        (s.join_policy.as_str(), s.allowed_email_domains.clone()),
        (
            "request",
            vec!["acme.co.uk".to_string(), "acme.com".to_string()]
        )
    );
    let bad_domain = SettingsPatch {
        allowed_email_domains: Some(vec!["not a domain".into()]),
        ..patch()
    };
    assert!(matches!(
        org::update(&mut tx, &act, bad_domain, false).await,
        Err(ApiError::Validation(_))
    ));
    tx.commit().await.unwrap();

    // The address is unique across organisations.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let r = org::update(
        &mut tx,
        &actor(b.admin),
        SettingsPatch {
            slug: Some("acme-hq".into()),
            ..patch()
        },
        false,
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_domain_needs_its_dns_token_and_only_one_organisation_can_hold_it(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    let b = world(&pool, "Beta").await;
    let mut ta = begin_tenant(&pool, a.tenant).await.unwrap();
    let d = org::add_domain(&mut ta, &actor(a.admin), "ERP.Acme.com", Some("atlas.io"))
        .await
        .unwrap();
    assert_eq!(d.domain, "erp.acme.com");
    assert_eq!(d.record_name, "_atlas-verify.erp.acme.com");
    assert!(d.record_value.len() >= 32 && !d.verified);
    for bad in [
        "localhost",
        "10.1.1.1",
        "x.atlas.io",
        "https://erp.acme.com",
    ] {
        assert!(
            matches!(
                org::add_domain(&mut ta, &actor(a.admin), bad, Some("atlas.io")).await,
                Err(ApiError::Validation(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        org::add_domain(&mut ta, &actor(a.admin), "erp.acme.com", None).await,
        Err(ApiError::Conflict(_))
    ));
    // The API checks DNS, then marks it verified.
    let (domain, token, verified) = org::domain_to_verify(&mut ta, d.id).await.unwrap();
    assert_eq!(
        (domain.as_str(), token.as_str(), verified),
        ("erp.acme.com", d.record_value.as_str(), false)
    );
    // Beta claims the same name meanwhile; claiming is allowed, but Acme verifies first and Beta cannot.
    let mut tb = begin_tenant(&pool, b.tenant).await.unwrap();
    let db = org::add_domain(&mut tb, &actor(b.admin), "erp.acme.com", None)
        .await
        .unwrap();
    assert_ne!(
        db.record_value, d.record_value,
        "each claim has its own token"
    );
    // Beta cannot see or verify Acme's row.
    assert!(matches!(
        org::domain_to_verify(&mut tb, d.id).await,
        Err(ApiError::NotFound(_))
    ));
    let v = org::mark_domain_verified(&mut ta, &actor(a.admin), d.id, "dns")
        .await
        .unwrap();
    assert!(v.verified);
    ta.commit().await.unwrap();
    assert!(matches!(
        org::mark_domain_verified(&mut tb, &actor(b.admin), db.id, "dns").await,
        Err(ApiError::Conflict(_))
    ));
    drop(tb);
    // Removing it frees it.
    let mut ta = begin_tenant(&pool, a.tenant).await.unwrap();
    org::remove_domain(&mut ta, &actor(a.admin), d.id)
        .await
        .unwrap();
    assert!(org::list_domains(&mut ta).await.unwrap().is_empty());
    assert!(matches!(
        org::remove_domain(&mut ta, &actor(a.admin), d.id).await,
        Err(ApiError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn five_domains_at_most(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    for i in 0..5 {
        org::add_domain(&mut tx, &actor(a.admin), &format!("erp{i}.acme.com"), None)
            .await
            .unwrap();
    }
    assert!(matches!(
        org::add_domain(&mut tx, &actor(a.admin), "erp9.acme.com", None).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn approving_a_request_makes_the_user_with_the_default_role_and_the_chosen_password(
    pool: PgPool,
) {
    let a = world(&pool, "Acme").await;
    let hash =
        "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$aGFzaGhhc2hoYXNoaGFzaGhhc2hoYXNoaGFzaGhhc2g";
    for email in ["jo@acme.com", "kim@acme.com"] {
        sqlx::query("INSERT INTO join_requests (tenant_id, email, display_name, password_hash) VALUES ($1, $2, 'Person', $3)")
            .bind(a.tenant)
            .bind(email)
            .bind(hash)
            .execute(&pool)
            .await
            .unwrap();
    }
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let act = actor(a.admin);
    let open = org::list_requests(&mut tx).await.unwrap();
    assert_eq!(open.len(), 2);
    // No default role yet: refused, nothing created.
    assert!(matches!(
        org::approve_request(&mut tx, &act, open[0].id, "iss").await,
        Err(ApiError::Conflict(_))
    ));
    sqlx::query("UPDATE tenants SET join_role_id = $1")
        .bind(a.viewer)
        .execute(&mut *tx)
        .await
        .unwrap();
    let user = org::approve_request(&mut tx, &act, open[0].id, "iss")
        .await
        .unwrap();
    let (role, cred): (String, String) = sqlx::query_as(
        "SELECT r.name, c.password_hash FROM user_roles ur JOIN roles r ON r.id = ur.role_id JOIN user_credentials c ON c.user_id = ur.user_id WHERE ur.user_id = $1",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((role.as_str(), cred.as_str()), ("viewer", hash));
    // The request no longer holds the hash, is no longer open, and cannot be approved twice.
    let kept: String = sqlx::query_scalar("SELECT password_hash FROM join_requests WHERE id = $1")
        .bind(open[0].id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_ne!(kept, hash);
    assert!(matches!(
        org::approve_request(&mut tx, &act, open[0].id, "iss").await,
        Err(ApiError::NotFound(_))
    ));
    org::reject_request(&mut tx, &act, open[1].id)
        .await
        .unwrap();
    assert!(org::list_requests(&mut tx).await.unwrap().is_empty());
    let audits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action LIKE 'join_request.%'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(audits, 2);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn requests_are_private_to_their_organisation(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    let b = world(&pool, "Beta").await;
    sqlx::query("INSERT INTO join_requests (tenant_id, email, display_name, password_hash) VALUES ($1, 'jo@acme.com', 'Jo', '$argon2id$x')")
        .bind(a.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(org::list_requests(&mut tx).await.unwrap().is_empty());
    let id: Uuid = sqlx::query_scalar("SELECT id FROM join_requests")
        .fetch_optional(&pool)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        org::reject_request(&mut tx, &actor(b.admin), id).await,
        Err(ApiError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_approver_cannot_hand_out_a_role_they_do_not_hold(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    // A second user with no roles at all, trying to approve into the viewer role.
    let nobody: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', 'nobody', 'nobody@acme.test') RETURNING id")
        .bind(a.tenant)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tenants SET join_role_id = $1 WHERE id = $2")
        .bind(a.viewer)
        .bind(a.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let req: Uuid = sqlx::query_scalar("INSERT INTO join_requests (tenant_id, email, display_name, password_hash) VALUES ($1, 'jo@acme.com', 'Jo', '$argon2id$x') RETURNING id")
        .bind(a.tenant)
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(org::approve_request(&mut tx, &actor(nobody), req, "iss")
        .await
        .is_err());
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    org::approve_request(&mut tx, &actor(a.admin), req, "iss")
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn deleting_needs_the_exact_name_is_audited_and_touches_only_this_organisation(pool: PgPool) {
    let a = world(&pool, "Acme").await;
    let b = world(&pool, "Beta").await;
    let act = actor(a.admin);
    for wrong in ["", "acme", "Beta", "Acme Ltd"] {
        let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
        let r = org::delete(&mut tx, &act, wrong).await;
        assert!(
            matches!(&r, Err(ApiError::Invalid { field, .. }) if field == "confirm"),
            "{wrong:?}"
        );
    }
    let live: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants WHERE deleted_at IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(live, 2);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    org::delete(&mut tx, &act, " Acme ").await.unwrap();
    tx.commit().await.unwrap();
    let deleted: Vec<String> =
        sqlx::query_scalar("SELECT name FROM tenants WHERE deleted_at IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(deleted, ["Acme"]);
    let audit = |t: Uuid| {
        let p = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM audit_logs WHERE tenant_id = $1 AND action = 'organisation.deleted'",
            )
            .bind(t)
            .fetch_one(&p)
            .await
            .unwrap()
        }
    };
    assert_eq!((audit(a.tenant).await, audit(b.tenant).await), (1, 0));
    // Deleted again: gone. Beta still works and cannot be deleted with Acme's name.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(matches!(
        org::delete(&mut tx, &act, "Acme").await,
        Err(ApiError::NotFound(_))
    ));
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        org::delete(&mut tx, &actor(b.admin), "Acme").await,
        Err(ApiError::Invalid { .. })
    ));
}
