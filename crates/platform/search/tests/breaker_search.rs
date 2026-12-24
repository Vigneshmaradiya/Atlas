//! Breaker attacks on saved-report search (PR B).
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

async fn user(pool: &PgPool, t: Uuid, tag: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'i', $2, $3) RETURNING id")
        .bind(t)
        .bind(format!("sub-{tag}-{t}"))
        .bind(format!("{tag}@example.test"))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn report(pool: &PgPool, t: Uuid, owner: Uuid, name: &str, shared: bool) -> Uuid {
    sqlx::query_scalar("INSERT INTO saved_reports (tenant_id, owner_id, name, dataset, definition, shared) VALUES ($1, $2, $3, 'sales', '{}', $4) RETURNING id")
        .bind(t).bind(owner).bind(name).bind(shared)
        .fetch_one(pool).await.unwrap()
}

fn names(r: &atlas_search::Results) -> Vec<String> {
    let mut v: Vec<String> = r
        .groups
        .iter()
        .filter(|g| g.kind == "report")
        .flat_map(|g| g.hits.iter().map(|h| h.label.clone()))
        .collect();
    v.sort();
    v
}

/// Wildcards, backslashes, 80 characters, unicode and emoji must match literally and never error.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn odd_queries_match_reports_literally(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let ann = user(&pool, t, "ann").await;
    let long = "x".repeat(80);
    for n in [
        "ab",
        "a_b",
        "100% done",
        "back\\slash",
        "Ünï 😀 report",
        "İstanbul",
        &long,
    ] {
        report(&pool, t, ann, n, false).await;
    }
    let p = perms(&["report.read"]);
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    for (query, want) in [
        ("a_", vec!["a_b"]),
        ("0%", vec!["100% done"]),
        ("\\s", vec!["back\\slash"]),
        ("k\\", vec!["back\\slash"]),
        ("😀 r", vec!["Ünï 😀 report"]),
        ("ünï", vec!["Ünï 😀 report"]),
        ("istanbul", vec!["İstanbul"]),
    ] {
        let r = search(&mut tx, &p, ann, query).await.unwrap_or_else(|e| {
            panic!("query {query:?} should not fail, got {e:?}");
        });
        assert_eq!(names(&r), want, "query {query:?}");
    }
    let r = search(&mut tx, &p, ann, &long).await.unwrap();
    assert_eq!(names(&r), vec![long.clone()]);
    assert!(matches!(
        search(&mut tx, &p, ann, &format!("{long}x")).await,
        Err(ApiError::Validation(_))
    ));
}

/// A NUL character in the query must be refused as a bad request, not blow up as a server error.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_nul_byte_in_the_query_is_a_validation_error_not_a_server_error(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let ann = user(&pool, t, "ann").await;
    report(&pool, t, ann, "Margin", false).await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let r = search(&mut tx, &perms(&["report.read"]), ann, "ma\u{0}rgin").await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "got {r:?}");
}

/// Unsharing a report must hide it from everyone but the owner at once; another tenant never sees it.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn unsharing_hides_a_report_and_tenants_never_mix(pool: PgPool) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    let (ann, bob, cy) = (
        user(&pool, a, "ann").await,
        user(&pool, a, "bob").await,
        user(&pool, b, "cy").await,
    );
    let id = report(&pool, a, ann, "Secret margin", true).await;
    report(&pool, b, cy, "Secret margin", true).await;
    let p = perms(&["report.read"]);
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    assert_eq!(
        names(&search(&mut tx, &p, bob, "secret").await.unwrap()).len(),
        1
    );
    sqlx::query("UPDATE saved_reports SET shared = false WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(names(&search(&mut tx, &p, bob, "secret").await.unwrap()).is_empty());
    assert_eq!(
        names(&search(&mut tx, &p, ann, "secret").await.unwrap()).len(),
        1
    );
    // The nil user (a caller without an identity) must not match any owner.
    assert!(names(&search(&mut tx, &p, Uuid::nil(), "secret").await.unwrap()).is_empty());
}
