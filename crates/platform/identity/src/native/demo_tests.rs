use super::tokens::tests::TEST_KEY;
use super::*;

const ISSUER: &str = "http://atlas.test";
const PASSWORD: &str = "correct horse battery";
const ROOMY: DemoOrg = DemoOrg {
    days: 7,
    max_orgs: 100,
    max_users: 25,
    max_per_hour: 1000,
};

fn signer() -> Signer {
    Signer::from_pem(TEST_KEY.as_bytes(), ISSUER).unwrap()
}

fn ctx<'a>(limit: bool) -> ClientCtx<'a> {
    ClientCtx {
        ip: "203.0.113.9",
        limit_by_ip: limit,
        user_agent: Some("tests"),
        request_id: Some("rid-d"),
    }
}

async fn org(pool: &PgPool, slug: &str, demo: Option<DemoOrg>) -> Result<Issued> {
    signup_with(
        pool,
        &signer(),
        SignupInput {
            organisation: slug,
            slug,
            admin_name: "Ada Admin",
            email: &format!("ada@{slug}.test"),
            password: PASSWORD,
        },
        1000,
        demo,
        &ctx(false),
    )
    .await
}

async fn count(pool: &PgPool, sql: &str, tenant: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn tenant_of(pool: &PgPool, slug: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM tenants WHERE slug = $1")
        .bind(slug)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A shared demo organisation with a company, as the seed leaves it.
async fn shared(pool: &PgPool, slug: &str) -> Uuid {
    org(pool, slug, None).await.unwrap();
    let t = tenant_of(pool, slug).await;
    sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Acme Demo')")
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    t
}

fn visit<'a>(max_users: i64) -> TryDemo<'a> {
    TryDemo {
        org_slug: "atlas-demo",
        days: 7,
        max_users,
        max_per_hour: 1000,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_demo_sign_ups_expire_and_the_sweep_drops_just_the_expired_whole(pool: PgPool) {
    org(&pool, "plain", None).await.unwrap();
    org(&pool, "keeper", Some(ROOMY)).await.unwrap();
    org(&pool, "goner", Some(ROOMY)).await.unwrap();
    let (plain, keeper, goner) = (
        tenant_of(&pool, "plain").await,
        tenant_of(&pool, "keeper").await,
        tenant_of(&pool, "goner").await,
    );
    let expiring: Vec<(String, bool)> =
        sqlx::query_as("SELECT slug, expires_at IS NOT NULL FROM tenants ORDER BY slug")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        expiring,
        [
            ("goner".to_string(), true),
            ("keeper".to_string(), true),
            ("plain".to_string(), false)
        ]
    );
    // Nothing is due yet.
    assert!(sweep_expired(&pool, "atlas-demo")
        .await
        .unwrap()
        .dropped
        .is_empty());

    // The expired one has a ledger-like append-only trail, a company and a session; the others have theirs.
    sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Gone Ltd')")
        .bind(goner)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE tenants SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(goner)
        .execute(&pool)
        .await
        .unwrap();
    let audit_before = |t| {
        count(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE tenant_id = $1",
            t,
        )
    };
    assert!(audit_before(goner).await > 0);
    let (keeper_audit, plain_audit) = (audit_before(keeper).await, audit_before(plain).await);

    let swept = sweep_expired(&pool, "atlas-demo").await.unwrap();
    assert_eq!(swept.dropped, [(goner, "goner".to_string())]);
    assert!(swept.failed.is_empty());
    for table in [
        "audit_logs",
        "users",
        "roles",
        "role_permissions",
        "companies",
        "auth_sessions",
        "refresh_tokens",
        "user_credentials",
        "user_roles",
    ] {
        let n = count(
            &pool,
            &format!("SELECT count(*) FROM {table} WHERE tenant_id = $1"),
            goner,
        )
        .await;
        assert_eq!(n, 0, "{table} rows of the dropped organisation remain");
    }
    assert_eq!(
        count(&pool, "SELECT count(*) FROM tenants WHERE id = $1", goner).await,
        0
    );
    // The others are untouched.
    assert_eq!(audit_before(keeper).await, keeper_audit);
    assert_eq!(audit_before(plain).await, plain_audit);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE tenant_id = $1",
            keeper
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE tenant_id = $1",
            plain
        )
        .await,
        1
    );
    // Idempotent, and the guards are back on: the audit trail is still append-only for everybody else.
    assert!(sweep_expired(&pool, "atlas-demo")
        .await
        .unwrap()
        .dropped
        .is_empty());
    assert!(!drop_tenant(&pool, goner).await.unwrap());
    assert!(sqlx::query("DELETE FROM audit_logs")
        .execute(&pool)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_drop_changes_nothing_and_is_tried_again(pool: PgPool) {
    org(&pool, "mine", None).await.unwrap();
    org(&pool, "stuck", Some(ROOMY)).await.unwrap();
    let t = tenant_of(&pool, "stuck").await;
    sqlx::query("UPDATE tenants SET expires_at = now() - interval '1 minute' WHERE slug = 'stuck'")
        .execute(&pool)
        .await
        .unwrap();
    // A guard that fires even with triggers off makes the last step of the drop fail.
    sqlx::query("CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'no'; END $$")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse BEFORE DELETE ON tenants FOR EACH ROW EXECUTE FUNCTION refuse()",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("ALTER TABLE tenants ENABLE ALWAYS TRIGGER refuse")
        .execute(&pool)
        .await
        .unwrap();
    let swept = sweep_expired(&pool, "atlas-demo").await.unwrap();
    assert!(swept.dropped.is_empty());
    assert_eq!(swept.failed.len(), 1);
    // All or nothing: the earlier deletes were rolled back with it.
    assert!(count(&pool, "SELECT count(*) FROM users WHERE tenant_id = $1", t).await > 0);
    assert!(
        count(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE tenant_id = $1",
            t
        )
        .await
            > 0
    );

    sqlx::query("DROP TRIGGER refuse ON tenants")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sweep_expired(&pool, "atlas-demo")
            .await
            .unwrap()
            .dropped
            .len(),
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM users WHERE tenant_id = $1", t).await,
        0
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_organisation_cap_counts_live_demo_organisations_only(pool: PgPool) {
    let two = DemoOrg {
        max_orgs: 2,
        ..ROOMY
    };
    org(&pool, "plain", None).await.unwrap();
    org(&pool, "one", Some(two)).await.unwrap();
    org(&pool, "two", Some(two)).await.unwrap();
    let r = org(&pool, "three", Some(two)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(m)) if m.contains("full")));
    // Nothing was made by the refused attempt, and an ordinary sign-up is not held to the cap.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tenants WHERE slug = 'three' AND $1 = $1",
            Uuid::nil()
        )
        .await,
        0
    );
    org(&pool, "plain2", None).await.unwrap();
    // An expired one no longer counts (it is waiting for the sweep).
    sqlx::query("UPDATE tenants SET expires_at = now() - interval '1 hour' WHERE slug = 'one'")
        .execute(&pool)
        .await
        .unwrap();
    org(&pool, "three", Some(two)).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_demo_organisation_cannot_grow_past_its_user_limit(pool: PgPool) {
    org(
        &pool,
        "small",
        Some(DemoOrg {
            max_users: 2,
            ..ROOMY
        }),
    )
    .await
    .unwrap();
    org(&pool, "big", None).await.unwrap();
    let add = |slug: &'static str, n: u32| {
        let pool = pool.clone();
        async move {
            sqlx::query("INSERT INTO users (tenant_id, issuer, subject, email) SELECT id, 'i', $2, $2 FROM tenants WHERE slug = $1")
                .bind(slug)
                .bind(format!("u{n}"))
                .execute(&pool)
                .await
        }
    };
    add("small", 1).await.unwrap(); // the administrator and this one: two
    let e = add("small", 2).await.unwrap_err();
    assert_eq!(
        e.as_database_error().and_then(|d| d.code()).as_deref(),
        Some("53400")
    );
    assert!(e.to_string().contains("limited to 2 users"));
    // An organisation without a limit is not held to one.
    for n in 10..14 {
        add("big", n).await.unwrap();
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn try_demo_needs_the_seeded_organisation(pool: PgPool) {
    let r = try_demo(&pool, &signer(), visit(10), &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(m)) if m.contains("demo-reset.sh")));
    // An organisation with that address but no company is not a seeded one.
    org(&pool, "atlas-demo", None).await.unwrap();
    let r = try_demo(&pool, &signer(), visit(10), &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(_))));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE expires_at IS NOT NULL AND $1 = $1",
            Uuid::nil()
        )
        .await,
        0
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_visitor_is_a_throw_away_sales_clerk_who_cannot_administer(pool: PgPool) {
    let demo = shared(&pool, "atlas-demo").await;
    org(&pool, "other", None).await.unwrap();
    let other = tenant_of(&pool, "other").await;
    let out = try_demo(&pool, &signer(), visit(10), &ctx(false))
        .await
        .unwrap();
    let claims = signer().verifier().verify(&out.access_token).await.unwrap();
    let user = crate::find_user(&pool, &claims.iss, &claims.sub)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.tenant_id, demo);

    // The role: standard sales_clerk only, able to write documents, unable to administer anybody.
    let roles: Vec<String> = sqlx::query_scalar(
        "SELECT r.name FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = $1",
    )
    .bind(user.id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(roles, [VISITOR_ROLE]);
    let can = crate::permissions(&pool, demo, user.id).await.unwrap();
    assert!(can.contains("sales_order.write") && can.contains("quotation.write"));
    for no in [
        "user.write",
        "user.read",
        "role.write",
        "organisation.manage",
        "audit.read",
        "journal.post",
    ] {
        assert!(!can.contains(no), "a visitor must not hold {no}");
    }
    // No password exists, so the account cannot be signed in to again.
    assert_eq!(count(&pool, "SELECT count(*) FROM user_credentials WHERE user_id = (SELECT id FROM users WHERE tenant_id = $1 AND expires_at IS NOT NULL)", demo).await, 0);
    // The visit is on the audit trail.
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_logs WHERE tenant_id = $1 AND action = 'demo.visitor_started'", demo).await, 1);

    // Isolation: through the tenant-scoped connection the visitor's organisation sees nothing of any other.
    let mut tx = begin_tenant(&pool, user.tenant_id).await.unwrap();
    for sql in [
        "SELECT count(*) FROM users WHERE tenant_id = $1",
        "SELECT count(*) FROM audit_logs WHERE tenant_id = $1",
        "SELECT count(*) FROM tenants WHERE id = $1",
        "SELECT count(*) FROM roles WHERE tenant_id = $1",
    ] {
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .bind(other)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0, "{sql}");
    }
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_expired_visitor_is_refused_everywhere(pool: PgPool) {
    shared(&pool, "atlas-demo").await;
    let out = try_demo(&pool, &signer(), visit(10), &ctx(false))
        .await
        .unwrap();
    let claims = signer().verifier().verify(&out.access_token).await.unwrap();
    assert!(crate::find_user(&pool, &claims.iss, &claims.sub)
        .await
        .unwrap()
        .is_some());
    sqlx::query("UPDATE users SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(out.user_id)
        .execute(&pool)
        .await
        .unwrap();
    // The bearer token no longer maps to a user (the API answers its ordinary 401), and the refresh token is dead.
    assert!(crate::find_user(&pool, &claims.iss, &claims.sub)
        .await
        .unwrap()
        .is_none());
    let r = refresh(&pool, &signer(), &out.refresh_token, &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::InvalidToken)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn visitor_limits_hold(pool: PgPool) {
    shared(&pool, "atlas-demo").await;
    // The installation-wide cap counts visitors that have not expired.
    try_demo(&pool, &signer(), visit(2), &ctx(false))
        .await
        .unwrap();
    let second = try_demo(&pool, &signer(), visit(2), &ctx(false))
        .await
        .unwrap();
    let r = try_demo(&pool, &signer(), visit(2), &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(m)) if m.contains("too many visitors")));
    sqlx::query("UPDATE users SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(second.user_id)
        .execute(&pool)
        .await
        .unwrap();
    try_demo(&pool, &signer(), visit(2), &ctx(false))
        .await
        .unwrap();

    // Per client address: ten an hour, then 429 (an address of its own: the starts above came from another).
    let own = ClientCtx {
        ip: "198.51.100.7",
        ..ctx(true)
    };
    for _ in 0..10 {
        try_demo(&pool, &signer(), visit(1000), &own).await.unwrap();
    }
    let r = try_demo(&pool, &signer(), visit(1000), &own).await;
    assert!(matches!(r, Err(NativeError::Locked)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn adopting_a_seeded_organisation_makes_it_the_shared_one(pool: PgPool) {
    // The seed makes "demo-seed" through sign-up in demo mode (so it would expire) and a company, with a known password.
    org(&pool, "keep-me", None).await.unwrap();
    org(&pool, "demo-seed", Some(ROOMY)).await.unwrap();
    let t = tenant_of(&pool, "demo-seed").await;
    sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Acme Demo')")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    adopt_shared(&pool, "demo-seed", "atlas-demo", false)
        .await
        .unwrap();
    assert_eq!(tenant_of(&pool, "atlas-demo").await, t);
    let (expires, cap): (Option<chrono::DateTime<Utc>>, Option<i32>) =
        sqlx::query_as("SELECT expires_at, max_users FROM tenants WHERE id = $1")
            .bind(t)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(expires.is_none() && cap.is_none());
    // The seeded administrator's password no longer works; the sweep leaves the organisation alone; a visitor gets in.
    let login = login(
        &pool,
        &signer(),
        LoginRequest {
            email: "ada@demo-seed.test",
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        &ctx(false),
    )
    .await;
    assert!(matches!(login, Err(NativeError::InvalidCredentials)));
    assert!(sweep_expired(&pool, "atlas-demo")
        .await
        .unwrap()
        .dropped
        .is_empty());
    try_demo(&pool, &signer(), visit(10), &ctx(false))
        .await
        .unwrap();
    // The address is taken now, so a second adoption is refused until the shared organisation is dropped.
    org(&pool, "again", Some(ROOMY)).await.unwrap();
    assert!(matches!(
        adopt_shared(&pool, "again", "atlas-demo", false).await,
        Err(NativeError::Conflict(_))
    ));
    assert!(drop_by_slug(&pool, "atlas-demo", "atlas-demo", false)
        .await
        .unwrap());
    assert!(!drop_by_slug(&pool, "atlas-demo", "atlas-demo", false)
        .await
        .unwrap());
    adopt_shared(&pool, "again", "atlas-demo", false)
        .await
        .unwrap();
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tenants WHERE id = $1",
            tenant_of(&pool, "keep-me").await
        )
        .await,
        1
    );
}

async fn partner_fixture(pool: &PgPool) -> (Uuid, Uuid) {
    org(pool, "mine", None).await.unwrap();
    org(pool, "xorg", Some(ROOMY)).await.unwrap();
    org(pool, "survivor", None).await.unwrap();
    let (x, sv) = (
        tenant_of(pool, "xorg").await,
        tenant_of(pool, "survivor").await,
    );
    let key = Uuid::new_v4();
    let cust: Uuid = sqlx::query_scalar(
        "INSERT INTO customers (tenant_id, code, name) VALUES ($1, 'C1', 'X Ltd') RETURNING id",
    )
    .bind(sv)
    .fetch_one(pool)
    .await
    .unwrap();
    let supp: Uuid = sqlx::query_scalar("INSERT INTO suppliers (tenant_id, code, name) VALUES ($1, 'S1', 'Survivor Ltd') RETURNING id")
        .bind(x)
        .fetch_one(pool)
        .await
        .unwrap();
    for (tenant, direction, kind, cust_id, supp_id, other) in [
        (sv, "outgoing", "customer", Some(cust), None, x),
        (x, "incoming", "supplier", None, Some(supp), sv),
    ] {
        sqlx::query("INSERT INTO partner_links (tenant_id, link_key, direction, local_kind, supplier_id, customer_id, counterparty_tenant_id, status) VALUES ($1, $2, $3, $4, $5, $6, $7, 'active')")
            .bind(tenant)
            .bind(key)
            .bind(direction)
            .bind(kind)
            .bind(supp_id)
            .bind(cust_id)
            .bind(other)
            .execute(pool)
            .await
            .unwrap();
    }
    // One message each way, and each side's own inbox record of the one it received.
    for (from, to, kind, dedupe) in [
        (sv, x, "purchase_order", "a"),
        (x, sv, "order_confirmation", "b"),
    ] {
        let m: Uuid = sqlx::query_scalar("INSERT INTO partner_messages (link_key, sender_tenant_id, recipient_tenant_id, kind, payload, sender_doc_id, dedupe_key) VALUES ($1, $2, $3, $4, '{}', $5, $6) RETURNING id")
            .bind(key)
            .bind(from)
            .bind(to)
            .bind(kind)
            .bind(Uuid::new_v4())
            .bind(dedupe)
            .fetch_one(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO partner_inbox (tenant_id, message_id, status) VALUES ($1, $2, 'processed')")
            .bind(to)
            .bind(m)
            .execute(pool)
            .await
            .unwrap();
    }
    (x, sv)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn dropping_an_organisation_leaves_a_linked_survivors_partner_data_intact(pool: PgPool) {
    let (x, sv) = partner_fixture(&pool).await;
    assert!(drop_tenant(&pool, x).await.unwrap());
    // X's own rows are gone ...
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM partner_links WHERE tenant_id = $1",
            x
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM partner_inbox WHERE tenant_id = $1",
            x
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM suppliers WHERE tenant_id = $1",
            x
        )
        .await,
        0
    );
    // ... the survivor keeps its link (revoked, no pointer), the message it sent, the one it received and its inbox record.
    let link: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT status, counterparty_tenant_id FROM partner_links WHERE tenant_id = $1",
    )
    .bind(sv)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(link, ("revoked".to_string(), None));
    assert_eq!(count(&pool, "SELECT count(*) FROM partner_messages WHERE sender_tenant_id = $1 OR recipient_tenant_id = $1", sv).await, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM partner_inbox WHERE tenant_id = $1",
            sv
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM customers WHERE tenant_id = $1",
            sv
        )
        .await,
        1
    );
    // When the survivor goes too, the messages that now belong to nobody go with it.
    assert!(drop_tenant(&pool, sv).await.unwrap());
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM partner_messages WHERE $1 = $1",
            Uuid::nil()
        )
        .await,
        0
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_drop_only_touches_tables_that_own_their_rows_by_tenant_id(pool: PgPool) {
    // Every foreign key to `tenants` whose column is not `tenant_id` must be one `drop_in` knows about. A new table that points at
    // tenants under another name fails here instead of silently leaving rows behind or wiping another organisation's.
    let odd: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.relname::text, a.attname::text FROM pg_constraint k
           JOIN pg_class c ON c.oid = k.conrelid JOIN pg_attribute a ON a.attrelid = k.conrelid AND a.attnum = ANY (k.conkey)
          WHERE k.contype = 'f' AND k.confrelid = 'public.tenants'::regclass AND a.attname <> 'tenant_id' ORDER BY 1, 2",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        odd,
        [(
            "partner_links".to_string(),
            "counterparty_tenant_id".to_string()
        )]
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_sweep_refuses_while_no_permanent_organisation_exists(pool: PgPool) {
    // Demo mode gives nobody a permanent organisation, so with only expiring ones the operator may have forgotten `demo keep`.
    org(&pool, "mine", Some(ROOMY)).await.unwrap();
    sqlx::query("UPDATE tenants SET expires_at = now() - interval '1 day'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(sweep_expired(&pool, "atlas-demo")
        .await
        .unwrap()
        .dropped
        .is_empty());
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tenants WHERE $1 = $1",
            Uuid::nil()
        )
        .await,
        1
    );
    // The shared demo organisation does not count as permanent either.
    shared(&pool, "atlas-demo").await;
    assert!(sweep_expired(&pool, "atlas-demo")
        .await
        .unwrap()
        .dropped
        .is_empty());
    sqlx::query("UPDATE tenants SET expires_at = NULL, max_users = NULL WHERE slug = 'mine'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sweep_expired(&pool, "atlas-demo")
            .await
            .unwrap()
            .dropped
            .len(),
        0
    );
    sqlx::query(
        "UPDATE tenants SET expires_at = now() - interval '1 day' WHERE slug = 'atlas-demo'",
    )
    .execute(&pool)
    .await
    .unwrap();
    // (now only `mine` is permanent and the shared one is due: it is dropped like any other)
    assert_eq!(
        sweep_expired(&pool, "atlas-demo")
            .await
            .unwrap()
            .dropped
            .len(),
        1
    );
    // An organisation without a slug (made before slugs, or by the dev seed) is still the operator's permanent one.
    sqlx::query("UPDATE tenants SET slug = NULL WHERE expires_at IS NULL")
        .execute(&pool)
        .await
        .unwrap();
    assert!(has_permanent_organisation(&pool, "atlas-demo")
        .await
        .unwrap());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn operator_commands_refuse_permanent_organisations_unless_forced(pool: PgPool) {
    org(&pool, "mine", None).await.unwrap();
    org(&pool, "seeded", Some(ROOMY)).await.unwrap();
    // drop: a permanent organisation that is not the shared one is refused; --force allows it; an expiring one is allowed.
    assert!(
        matches!(drop_by_slug(&pool, "mine", "atlas-demo", false).await, Err(NativeError::Conflict(m)) if m.contains("--force"))
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tenants WHERE slug = 'mine' AND $1 = $1",
            Uuid::nil()
        )
        .await,
        1
    );
    // adopt / replace: only an expiring (freshly seeded) organisation may become the shared one.
    assert!(
        matches!(adopt_shared(&pool, "mine", "atlas-demo", false).await, Err(NativeError::Conflict(m)) if m.contains("--force"))
    );
    assert!(matches!(
        replace_shared(&pool, "mine", "atlas-demo", false).await,
        Err(NativeError::Conflict(_))
    ));
    assert!(drop_by_slug(&pool, "seeded", "atlas-demo", false)
        .await
        .unwrap());
    assert!(drop_by_slug(&pool, "mine", "atlas-demo", true)
        .await
        .unwrap());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn replace_is_all_or_nothing(pool: PgPool) {
    org(&pool, "mine", None).await.unwrap();
    let old = shared(&pool, "atlas-demo").await;
    // A replacement that cannot be adopted (it does not exist, then it does not expire) leaves the old demo organisation whole.
    assert!(replace_shared(&pool, "ghost", "atlas-demo", false)
        .await
        .is_err());
    assert!(replace_shared(&pool, "mine", "atlas-demo", false)
        .await
        .is_err());
    assert_eq!(tenant_of(&pool, "atlas-demo").await, old);
    assert!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE tenant_id = $1",
            old
        )
        .await
            > 0
    );
    assert!(
        count(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE tenant_id = $1",
            old
        )
        .await
            > 0
    );
    // The good case: the old one is gone and the new one has its address.
    org(&pool, "fresh", Some(ROOMY)).await.unwrap();
    let fresh = tenant_of(&pool, "fresh").await;
    replace_shared(&pool, "fresh", "atlas-demo", false)
        .await
        .unwrap();
    assert_eq!(tenant_of(&pool, "atlas-demo").await, fresh);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM tenants WHERE id = $1", old).await,
        0
    );
    // The guards are back on after the drop inside the same transaction.
    assert!(sqlx::query("DELETE FROM audit_logs")
        .execute(&pool)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_drop_waits_for_whoever_holds_the_organisation(pool: PgPool) {
    org(&pool, "mine", None).await.unwrap();
    org(&pool, "busy", Some(ROOMY)).await.unwrap();
    let t = tenant_of(&pool, "busy").await;
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM tenants WHERE id = $1 FOR UPDATE")
        .bind(t)
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    let p2 = pool.clone();
    let task = tokio::spawn(async move { drop_tenant(&p2, t).await });
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    assert!(!task.is_finished(), "the drop must wait for the lock");
    holder.commit().await.unwrap();
    assert!(task.await.unwrap().unwrap());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_global_hourly_throttle_works_without_a_usable_address(pool: PgPool) {
    shared(&pool, "atlas-demo").await;
    let cfg = |n| TryDemo {
        org_slug: "atlas-demo",
        days: 7,
        max_users: 1000,
        max_per_hour: n,
    };
    for _ in 0..3 {
        try_demo(&pool, &signer(), cfg(3), &ctx(false))
            .await
            .unwrap();
    }
    let r = try_demo(&pool, &signer(), cfg(3), &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(m)) if m.contains("Too many people")));
    // The same for demo sign-ups.
    let one = DemoOrg {
        max_per_hour: 1,
        ..ROOMY
    };
    org(&pool, "aaa1", Some(one)).await.unwrap();
    let r = org(&pool, "aaa2", Some(one)).await;
    assert!(matches!(r, Err(NativeError::Unavailable(m)) if m.contains("Too many organisations")));
}
