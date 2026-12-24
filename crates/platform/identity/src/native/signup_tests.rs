use super::tokens::tests::TEST_KEY;
use super::*;
use crate::org;

const ISSUER: &str = "http://atlas.test";
const PASSWORD: &str = "correct horse battery";

fn signer() -> Signer {
    Signer::from_pem(TEST_KEY.as_bytes(), ISSUER).unwrap()
}

fn ctx<'a>(limit: bool) -> ClientCtx<'a> {
    ClientCtx {
        ip: "203.0.113.7",
        limit_by_ip: limit,
        user_agent: Some("tests"),
        request_id: Some("rid-s"),
    }
}

async fn sign_up(pool: &PgPool, org: &str, slug: &str, email: &str) -> Result<Issued> {
    signup(
        pool,
        &signer(),
        SignupInput {
            organisation: org,
            slug,
            admin_name: "Ada Admin",
            email,
            password: PASSWORD,
        },
        200,
        &ctx(false),
    )
    .await
}

async fn sign_in(pool: &PgPool, email: &str, organisation: Option<&str>) -> Result<Issued> {
    login(
        pool,
        &signer(),
        LoginRequest {
            email,
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation,
        },
        &ctx(false),
    )
    .await
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reserved_names_match_between_rust_and_sql(pool: PgPool) {
    for r in org::RESERVED {
        let sql: bool = sqlx::query_scalar("SELECT atlas_slug_reserved($1)")
            .bind(r)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(sql, "{r} is reserved in Rust but not in SQL");
        let insert = sqlx::query("INSERT INTO tenants (name, slug) VALUES ('x', $1)")
            .bind(r)
            .execute(&pool)
            .await;
        assert!(insert.is_err(), "the table accepted reserved slug {r}");
    }
    // Same number of names on both sides (nothing reserved only in SQL).
    let src: String =
        sqlx::query_scalar("SELECT prosrc FROM pg_proc WHERE proname = 'atlas_slug_reserved'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(src.matches('\'').count() / 2, org::RESERVED.len());
    for bad in ["ab", "-abc", "abc-", "Abc", "a_b_c"] {
        assert!(
            sqlx::query("INSERT INTO tenants (name, slug) VALUES ('x', $1)")
                .bind(bad)
                .execute(&pool)
                .await
                .is_err(),
            "{bad}"
        );
    }
    sqlx::query("INSERT INTO tenants (name, slug) VALUES ('ok', 'ok-1')")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sqlx::query("INSERT INTO tenants (name, slug) VALUES ('dup', 'ok-1')")
            .execute(&pool)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn signup_makes_the_organisation_its_admin_and_a_session_at_once(pool: PgPool) {
    let out = sign_up(&pool, "Acme Ltd", "acme", "Ada@Acme.test")
        .await
        .unwrap();
    assert_eq!(out.email.as_deref(), Some("ada@acme.test"));
    let claims = signer().verifier().verify(&out.access_token).await.unwrap();
    assert_eq!(claims.sub, out.subject);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM tenants WHERE slug = 'acme' AND name = 'Acme Ltd'"
        )
        .await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM roles").await,
        count(&pool, "SELECT count(*) FROM roles WHERE standard").await
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE r.name = 'admin'").await, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM user_credentials").await,
        1
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM auth_sessions").await, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE action = 'organisation.signed_up'"
        )
        .await,
        1
    );
    // No company: the setup wizard makes the first one.
    assert_eq!(count(&pool, "SELECT count(*) FROM companies").await, 0);
    // The person can sign in again with the password they chose.
    sign_in(&pool, "ada@acme.test", Some("acme")).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_signup_leaves_nothing_behind(pool: PgPool) {
    sign_up(&pool, "Acme", "acme", "ada@acme.test")
        .await
        .unwrap();
    // Same email, new address: the user insert fails after the tenant was inserted, so the tenant must roll back too.
    let again = sign_up(&pool, "Other", "other", "ada@acme.test").await;
    assert!(matches!(again, Err(NativeError::Conflict(_))));
    assert_eq!(count(&pool, "SELECT count(*) FROM tenants").await, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM roles WHERE name = 'admin'").await,
        1
    );
    // Bad input is refused before anything is written.
    for (org, slug, email) in [
        ("", "fine", "x@y.test"),
        ("N", "www", "x@y.test"),
        ("N", "fine", "nope"),
    ] {
        assert!(matches!(
            sign_up(&pool, org, slug, email).await,
            Err(NativeError::Policy(_))
        ));
    }
    let weak = signup(
        &pool,
        &signer(),
        SignupInput {
            organisation: "N",
            slug: "fine",
            admin_name: "Ann",
            email: "ann@y.test",
            password: "short",
        },
        200,
        &ctx(false),
    )
    .await;
    assert!(matches!(weak, Err(NativeError::Policy(_))));
    assert_eq!(count(&pool, "SELECT count(*) FROM tenants").await, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_signups_racing_for_one_address_produce_one_organisation(pool: PgPool) {
    let (a, b) = tokio::join!(
        sign_up(&pool, "First", "race-co", "a@one.test"),
        sign_up(&pool, "Second", "race-co", "b@two.test")
    );
    assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1, "exactly one wins");
    assert!([a, b]
        .into_iter()
        .any(|r| matches!(r, Err(NativeError::Conflict(_)))));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM tenants WHERE slug = 'race-co'").await,
        1
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn organisations_cannot_see_each_other_and_sign_in_is_scoped(pool: PgPool) {
    let a = sign_up(&pool, "Acme", "acme", "ada@acme.test")
        .await
        .unwrap();
    sign_up(&pool, "Beta", "beta", "bob@beta.test")
        .await
        .unwrap();
    let tenant_a: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(a.user_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    let beta: Uuid = sqlx::query_scalar("SELECT id FROM tenants WHERE slug = 'beta'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, tenant_a).await.unwrap();
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let tenants: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM roles WHERE name = 'admin'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!((users, tenants, roles), (1, 1, 1));
    // Writing into another organisation's domain list is refused by RLS.
    let steal = sqlx::query("INSERT INTO tenant_domains (tenant_id, domain, verify_token) VALUES ($1, 'x.example.org', repeat('a', 32))")
        .bind(beta)
        .execute(&mut *tx)
        .await;
    assert!(steal.is_err());
    drop(tx);
    // Sign-in: its own address works, no address works, another organisation's address gives the generic failure.
    sign_in(&pool, "ada@acme.test", Some("acme")).await.unwrap();
    sign_in(&pool, "ada@acme.test", None).await.unwrap();
    assert!(matches!(
        sign_in(&pool, "ada@acme.test", Some("beta")).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        sign_in(&pool, "ada@acme.test", Some("nowhere")).await,
        Err(NativeError::InvalidCredentials)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn hosts_resolve_to_public_fields_only_and_only_when_verified(pool: PgPool) {
    let a = sign_up(&pool, "Acme Ltd", "acme", "ada@acme.test")
        .await
        .unwrap();
    let t: Uuid = sqlx::query_scalar("SELECT id FROM tenants WHERE slug = 'acme'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let base = Some("example.com");
    let r = org::resolve_host(&pool, "Acme.Example.com:8443", base)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        r,
        org::PublicOrg {
            name: "Acme Ltd".into(),
            slug: "acme".into(),
            has_logo: false
        }
    );
    assert!(org::resolve_host(&pool, "nobody.example.com", base)
        .await
        .unwrap()
        .is_none());
    assert!(org::resolve_host(&pool, "a.b.example.com", base)
        .await
        .unwrap()
        .is_none());
    assert!(org::resolve_host(&pool, "example.com", base)
        .await
        .unwrap()
        .is_none());
    // A claimed but unverified domain resolves to nothing; verified, it resolves.
    sqlx::query("INSERT INTO tenant_domains (tenant_id, domain, verify_token) VALUES ($1, 'erp.acme.test', repeat('b', 32))").bind(t).execute(&pool).await.unwrap();
    assert!(org::resolve_host(&pool, "erp.acme.test", base)
        .await
        .unwrap()
        .is_none());
    assert!(
        !org::host_allowed(&pool, "erp.acme.test", base, Some("atlas.example.com"))
            .await
            .unwrap()
    );
    sqlx::query("UPDATE tenant_domains SET verified_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        org::resolve_host(&pool, "erp.acme.test", base)
            .await
            .unwrap()
            .unwrap()
            .slug,
        "acme"
    );
    assert!(org::host_allowed(&pool, "erp.acme.test", base, None)
        .await
        .unwrap());
    assert!(org::host_allowed(&pool, "acme.example.com", base, None)
        .await
        .unwrap());
    assert!(
        org::host_allowed(&pool, "atlas.example.com", base, Some("atlas.example.com"))
            .await
            .unwrap()
    );
    assert!(
        !org::host_allowed(&pool, "evil.example.org", base, Some("atlas.example.com"))
            .await
            .unwrap()
    );
    // The logo flag follows branding.
    sqlx::query("INSERT INTO branding_logos (tenant_id, content_type, bytes, updated_by) VALUES ($1, 'image/png', '\\x89'::bytea, $2)")
        .bind(t)
        .bind(a.user_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        org::resolve_host(&pool, "acme.example.com", base)
            .await
            .unwrap()
            .unwrap()
            .has_logo
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_one_organisation_can_verify_a_domain(pool: PgPool) {
    sign_up(&pool, "Acme", "acme", "ada@acme.test")
        .await
        .unwrap();
    sign_up(&pool, "Beta", "beta", "bob@beta.test")
        .await
        .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants ORDER BY slug")
        .fetch_all(&pool)
        .await
        .unwrap();
    for t in &ids {
        sqlx::query("INSERT INTO tenant_domains (tenant_id, domain, verify_token) VALUES ($1, 'shared.example.org', repeat('c', 32))").bind(t).execute(&pool).await.unwrap();
    }
    let verify = |t: Uuid| {
        sqlx::query("UPDATE tenant_domains SET verified_at = now() WHERE tenant_id = $1")
            .bind(t)
            .execute(&pool)
    };
    verify(ids[0]).await.unwrap();
    assert!(
        verify(ids[1]).await.is_err(),
        "a second organisation must not verify the same domain"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn limits_stop_floods(pool: PgPool) {
    let input = |organisation, email| SignupInput {
        organisation,
        slug: "abc",
        admin_name: "Ann",
        email,
        password: PASSWORD,
    };
    // Five attempts from one real address in an hour (even failed ones) use the allowance; the sixth is refused.
    for _ in 0..5 {
        let r = signup(&pool, &signer(), input("", "a@b.test"), 200, &ctx(true)).await;
        assert!(matches!(r, Err(NativeError::Policy(_))));
    }
    let r = signup(&pool, &signer(), input("N", "a@b.test"), 200, &ctx(true)).await;
    assert!(matches!(r, Err(NativeError::Locked)));
    // The daily cap counts organisations created in the last 24 hours.
    let r = signup(&pool, &signer(), input("N", "ann@b.test"), 0, &ctx(false)).await;
    assert!(matches!(r, Err(NativeError::Policy(m)) if m.contains("paused")));
    assert!(no_organisations(&pool).await.unwrap());
    sign_up(&pool, "N", "abc", "ann@b.test").await.unwrap();
    assert!(!no_organisations(&pool).await.unwrap());
}

async fn join(pool: &PgPool, email: &str, verified: bool) -> Result<Joined> {
    request_join(
        pool,
        ISSUER,
        "acme",
        "Jo Joiner",
        email,
        PASSWORD,
        verified,
        &ctx(false),
    )
    .await
}

async fn set_policy(pool: &PgPool, policy: &str) {
    sqlx::query("UPDATE tenants SET join_policy = $1, allowed_email_domains = ARRAY['acme.test'], join_role_id = (SELECT id FROM roles WHERE name = 'viewer')")
        .bind(policy)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn join_policy_decides_what_a_matching_email_gets(pool: PgPool) {
    sign_up(&pool, "Acme", "acme", "ada@acme.test")
        .await
        .unwrap();
    // none: refused like every other bad case.
    assert!(matches!(
        join(&pool, "jo@acme.test", false).await,
        Err(NativeError::Policy(_))
    ));
    // request: a pending request, no user, no sign-in.
    set_policy(&pool, "request").await;
    assert_eq!(
        join(&pool, "jo@acme.test", false).await.unwrap(),
        Joined::Pending
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM join_requests WHERE status = 'pending' AND email = 'jo@acme.test'").await, 1);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE email = 'jo@acme.test'"
        )
        .await,
        0
    );
    assert!(matches!(
        sign_in(&pool, "jo@acme.test", Some("acme")).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(
        matches!(
            join(&pool, "jo@acme.test", false).await,
            Err(NativeError::Conflict(_))
        ),
        "one open request per email"
    );
    // Foreign domain and existing account.
    assert!(matches!(
        join(&pool, "jo@other.test", false).await,
        Err(NativeError::Policy(_))
    ));
    assert!(matches!(
        join(&pool, "ada@acme.test", false).await,
        Err(NativeError::Conflict(_))
    ));
    // auto without a verified email behaves like request; with one the person is a member with the default role.
    set_policy(&pool, "auto").await;
    assert_eq!(
        join(&pool, "kim@acme.test", false).await.unwrap(),
        Joined::Pending
    );
    assert_eq!(
        join(&pool, "lee@acme.test", true).await.unwrap(),
        Joined::Member
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM user_roles ur JOIN users u ON u.id = ur.user_id JOIN roles r ON r.id = ur.role_id WHERE u.email = 'lee@acme.test' AND r.name = 'viewer'").await,
        1
    );
    sign_in(&pool, "lee@acme.test", Some("acme")).await.unwrap();
    // A wrong slug is the same refusal.
    let r = request_join(
        &pool,
        ISSUER,
        "nowhere",
        "Jo",
        "jo@acme.test",
        PASSWORD,
        true,
        &ctx(false),
    )
    .await;
    assert!(matches!(r, Err(NativeError::Policy(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_joining_policy_needs_a_default_role(pool: PgPool) {
    sign_up(&pool, "Acme", "acme", "ada@acme.test")
        .await
        .unwrap();
    assert!(sqlx::query("UPDATE tenants SET join_policy = 'request'")
        .execute(&pool)
        .await
        .is_err());
}

/// A refused sign-up names the input (its JSON key) the web form should mark, the first one `signup_with` would refuse.
#[test]
fn invalid_field_names_the_first_refused_input() {
    let base = || SignupInput {
        organisation: "Acme Ltd",
        slug: "acme-ltd",
        admin_name: "Ada Lovelace",
        email: "ada@acme.test",
        password: PASSWORD,
    };
    assert_eq!(invalid_field(&base()), None);
    let with = |f: fn(&mut SignupInput<'static>)| {
        let mut i = base();
        f(&mut i);
        invalid_field(&i)
    };
    assert_eq!(with(|i| i.organisation = " "), Some("organisation"));
    assert_eq!(with(|i| i.slug = "Bad Slug!"), Some("slug"));
    assert_eq!(with(|i| i.admin_name = ""), Some("admin_name"));
    assert_eq!(with(|i| i.email = "not-an-email"), Some("email"));
    assert_eq!(with(|i| i.password = "short"), Some("password"));
    // The same order `signup_with` checks in.
    assert_eq!(
        with(|i| {
            i.slug = "x";
            i.password = "short"
        }),
        Some("slug")
    );
}
