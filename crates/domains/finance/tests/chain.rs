use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::journal::*;
use atlas_finance::*;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

#[allow(dead_code)]
struct W {
    tenant: Uuid,
    company: Uuid,
    alice: Uuid,
    bob: Uuid,
    period: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}
fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}
fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

/// A tenant with two users, a company with the template chart and an open period for January 2026 (committed).
async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut users = Vec::new();
    for s in ["alice", "bob"] {
        users.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id")
                .bind(tenant)
                .bind(format!("{name}-{s}"))
                .fetch_one(pool)
                .await
                .unwrap(),
        );
    }
    let a = act(users[0]);
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    apply_template(&mut tx, &a, co.id).await.unwrap();
    let p = create_period(
        &mut tx,
        &a,
        PeriodInput {
            company_id: co.id,
            name: "2026-01".into(),
            start_date: date("2026-01-01"),
            end_date: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        alice: users[0],
        bob: users[1],
        period: p.id,
    }
}

async fn account(pool: &PgPool, w: &W, code: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    list_accounts(&mut tx, Some(w.company))
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.code == code)
        .unwrap()
        .id
}

fn line(account_id: Uuid, debit: &str, credit: &str) -> LineInput {
    LineInput {
        account_id,
        debit: d(debit),
        credit: d(credit),
        description: None,
        cost_centre_id: None,
    }
}

fn entry(w: &W, day: &str, lines: Vec<LineInput>) -> EntryInput {
    EntryInput {
        company_id: w.company,
        entry_date: date(day),
        currency: "EUR".into(),
        memo: None,
        lines,
    }
}

/// Alice writes a cash/sales entry of `amount` on `day`; returns its id (draft, committed).
async fn draft(pool: &PgPool, w: &W, day: &str, amount: &str) -> Uuid {
    let (cash, sales) = (
        account(pool, w, "1100").await,
        account(pool, w, "4100").await,
    );
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = create(
        &mut tx,
        &act(w.alice),
        entry(
            w,
            day,
            vec![line(cash, amount, "0"), line(sales, "0", amount)],
        ),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    e.header.id
}

async fn post_as(pool: &PgPool, w: &W, user: Uuid, id: Uuid) -> Result<Entry, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = post(&mut tx, &act(user), id).await?;
    tx.commit().await.unwrap();
    Ok(e)
}

// ---- Ledger hash chain (ADR 0055) ----
use atlas_audit::chain::{self, Report};
use std::time::Instant;

async fn verify_one(pool: &PgPool, tenant: Uuid, chain_key: &str) -> Report {
    let mut tx = pool.begin().await.unwrap();
    let r = chain::verify(&mut tx, tenant, chain_key, false)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    r
}

fn journal_key(w: &W) -> String {
    format!("journal:{}", w.company)
}

/// Draft by alice, posted by bob.
async fn posted(pool: &PgPool, w: &W, day: &str, amount: &str) -> Uuid {
    let id = draft(pool, w, day, amount).await;
    post_as(pool, w, w.bob, id).await.unwrap();
    id
}

async fn seqs(pool: &PgPool, w: &W) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT seq FROM journal_entries WHERE tenant_id = $1 AND seq IS NOT NULL ORDER BY seq",
    )
    .bind(w.tenant)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn off(pool: &PgPool, sql: &str) {
    sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn chain_links_across_postings_and_reversals_and_rust_matches_the_trigger(pool: PgPool) {
    let w = world(&pool, "A").await;
    let first = posted(&pool, &w, "2026-01-05", "100").await;
    posted(&pool, &w, "2026-01-06", "200").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rev = reverse(
        &mut tx,
        &act(w.bob),
        first,
        ReverseInput {
            entry_date: Some(date("2026-01-07")),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    post_as(&pool, &w, w.alice, rev.header.id).await.unwrap();

    assert_eq!(seqs(&pool, &w).await, vec![1, 2, 3]);
    // Each row names the previous row's hash.
    let linked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM journal_entries e JOIN journal_entries p ON p.tenant_id = e.tenant_id AND p.company_id = e.company_id AND p.seq = e.seq - 1 WHERE e.prev_hash = p.entry_hash",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(linked, 2);
    // verify recomputes in Rust from raw values: success also proves the bytes equal the trigger's.
    let j = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    assert!(j.ok && j.rows_checked == 3 && j.last_seq == 3, "{j:?}");
    let a = verify_one(&pool, w.tenant, "audit").await;
    assert!(a.ok && a.rows_checked > 6, "{a:?}");
    let heads = chain::heads(&mut pool.acquire().await.unwrap(), Some(w.tenant))
        .await
        .unwrap();
    assert_eq!(heads.len(), 2);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tampering_is_found_at_the_exact_row(pool: PgPool) {
    let w = world(&pool, "A").await;
    posted(&pool, &w, "2026-01-05", "100").await;
    let mid = posted(&pool, &w, "2026-01-06", "200").await;
    posted(&pool, &w, "2026-01-07", "300").await;
    // The append-only trigger refuses, as it should...
    assert!(sqlx::query(
        "UPDATE journal_lines SET debit = 201 WHERE entry_id = $1 AND line_no = 1"
    )
    .bind(mid)
    .execute(&pool)
    .await
    .is_err());
    // ...so an owner who edits history has to switch it off first.
    off(
        &pool,
        "ALTER TABLE journal_lines DISABLE TRIGGER jl_immutable",
    )
    .await;
    sqlx::query("UPDATE journal_lines SET debit = 201 WHERE entry_id = $1 AND line_no = 1")
        .bind(mid)
        .execute(&pool)
        .await
        .unwrap();
    let r = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    let b = r.first_break.clone().expect("tamper must be found");
    assert!(!r.ok);
    assert_eq!(
        (b.seq, b.entry_id.as_deref()),
        (Some(2), Some(mid.to_string().as_str()))
    );
    assert!(
        b.reason.contains("entry_hash") && b.expected != b.stored,
        "{b:?}"
    );
    assert_eq!(r.rows_checked, 1);

    // A deleted audit row is a gap; a changed one is a hash mismatch at that row.
    off(
        &pool,
        "ALTER TABLE audit_logs DISABLE TRIGGER audit_logs_no_change",
    )
    .await;
    sqlx::query("UPDATE audit_logs SET action = 'x' WHERE tenant_id = $1 AND seq = 2")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let a = verify_one(&pool, w.tenant, "audit").await;
    assert_eq!(a.first_break.unwrap().seq, Some(2));
    sqlx::query("DELETE FROM audit_logs WHERE tenant_id = $1 AND seq = 1")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let a = verify_one(&pool, w.tenant, "audit").await;
    let b = a.first_break.unwrap();
    assert_eq!(b.seq, Some(2));
    assert!(b.reason.contains("gap"), "{b:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn unchained_posts_and_a_removed_tail_are_found(pool: PgPool) {
    let w = world(&pool, "A").await;
    posted(&pool, &w, "2026-01-05", "100").await;
    // Posted while the chain trigger was off: no seq after the chain started.
    off(
        &pool,
        "ALTER TABLE journal_entries DISABLE TRIGGER je_zchain",
    )
    .await;
    posted(&pool, &w, "2026-01-06", "200").await;
    let r = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    assert!(r.first_break.unwrap().reason.contains("no seq"));
    off(
        &pool,
        "ALTER TABLE journal_entries ENABLE TRIGGER je_zchain",
    )
    .await;
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_removed_tail_and_a_removed_head_are_found(pool: PgPool) {
    let w = world(&pool, "A").await;
    posted(&pool, &w, "2026-01-05", "100").await;
    posted(&pool, &w, "2026-01-06", "200").await;
    // The head says 5 rows but only two exist: rows at the end were removed.
    sqlx::query("UPDATE ledger_chain_heads SET last_seq = 5 WHERE tenant_id = $1 AND chain LIKE 'journal:%'")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let r = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    let b = r.first_break.unwrap();
    assert!(b.reason.contains("head says seq 5"), "{b:?}");
    // The head row itself deleted.
    sqlx::query("DELETE FROM ledger_chain_heads WHERE tenant_id = $1 AND chain LIKE 'journal:%'")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let r = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    assert!(!r.ok && r.first_break.unwrap().reason.contains("head is missing"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn many_lines_unicode_memo_and_cost_centre_match_the_trigger(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (cash, sales) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "4100").await,
    );
    let cc: Uuid = sqlx::query_scalar(
        "INSERT INTO cost_centres (tenant_id, company_id, code, name) VALUES ($1, $2, 'CC1', 'Ops') RETURNING id",
    )
    .bind(w.tenant)
    .bind(w.company)
    .fetch_one(&pool)
    .await
    .unwrap();
    // 12 lines: line 10 sorts before line 2 as text, so a wrong order shows as a false break.
    let mut lines = Vec::new();
    for i in 0..6 {
        let mut dr = line(cash, "10", "0");
        dr.description = Some(format!("Caf\u{e9} \u{2013} \u{20ac} {i}"));
        dr.cost_centre_id = (i % 2 == 0).then_some(cc);
        lines.push(dr);
        lines.push(line(sales, "0", "10"));
    }
    let mut input = entry(&w, "2026-01-05", lines);
    input.memo = Some("M\u{e9}mo \u{fc}n\u{ef}c\u{f6}de".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = create(&mut tx, &act(w.alice), input).await.unwrap();
    tx.commit().await.unwrap();
    post_as(&pool, &w, w.bob, e.header.id).await.unwrap();
    let r = verify_one(&pool, w.tenant, &journal_key(&w)).await;
    assert!(r.ok && r.rows_checked == 1, "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn concurrent_postings_never_fork_or_repeat_a_seq(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut ids = Vec::new();
    for i in 0..8 {
        ids.push(draft(&pool, &w, "2026-01-05", &format!("{}", 10 + i)).await);
    }
    let mut tasks = Vec::new();
    for id in ids {
        let (pool, tenant, bob) = (pool.clone(), w.tenant, w.bob);
        tasks.push(tokio::spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            post(&mut tx, &act(bob), id).await.unwrap();
            tx.commit().await.unwrap();
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(seqs(&pool, &w).await, (1..=8).collect::<Vec<i64>>());
    assert!(verify_one(&pool, w.tenant, &journal_key(&w)).await.ok);
    assert!(verify_one(&pool, w.tenant, "audit").await.ok);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_have_independent_chains(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    posted(&pool, &a, "2026-01-05", "100").await;
    posted(&pool, &a, "2026-01-06", "100").await;
    posted(&pool, &b, "2026-01-05", "100").await;
    assert_eq!(seqs(&pool, &a).await, vec![1, 2]);
    assert_eq!(seqs(&pool, &b).await, vec![1]);
    let first: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT prev_hash FROM journal_entries WHERE seq = 1 ORDER BY tenant_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_ne!(first[0], first[1], "each chain starts from its own genesis");
    assert!(verify_one(&pool, a.tenant, &journal_key(&a)).await.ok);
    assert!(verify_one(&pool, b.tenant, &journal_key(&b)).await.ok);
    // The app role sees only its own tenant's heads and cannot write them.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM ledger_chain_heads")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 2);
    assert!(sqlx::query("UPDATE ledger_chain_heads SET last_seq = 0")
        .execute(&mut *tx)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn backfill_is_idempotent_and_the_first_post_does_it_automatically(pool: PgPool) {
    // History written before the chain existed: both triggers off.
    off(
        &pool,
        "ALTER TABLE journal_entries DISABLE TRIGGER je_zchain",
    )
    .await;
    off(
        &pool,
        "ALTER TABLE audit_logs DISABLE TRIGGER audit_logs_chain",
    )
    .await;
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    for w in [&a, &b] {
        posted(&pool, w, "2026-01-05", "100").await;
        posted(&pool, w, "2026-01-06", "200").await;
    }
    // The legal-number function (ADR 0056) takes the audit head on the first posting, which would start the chain early:
    // put the audit log back to "written before the chain existed".
    off(&pool, "ALTER TABLE audit_logs DISABLE TRIGGER USER").await;
    off(
        &pool,
        "UPDATE audit_logs SET seq = NULL, prev_hash = NULL, entry_hash = NULL",
    )
    .await;
    off(&pool, "DELETE FROM ledger_chain_heads").await;
    off(&pool, "ALTER TABLE audit_logs ENABLE TRIGGER USER").await;
    off(
        &pool,
        "ALTER TABLE journal_entries ENABLE TRIGGER je_zchain",
    )
    .await;
    off(
        &pool,
        "ALTER TABLE audit_logs ENABLE TRIGGER audit_logs_chain",
    )
    .await;
    assert!(seqs(&pool, &a).await.is_empty());

    // Explicit, twice.
    let mut c = pool.acquire().await.unwrap();
    let n1 = chain::backfill(&mut c, a.tenant).await.unwrap();
    let n2 = chain::backfill(&mut c, a.tenant).await.unwrap();
    assert!(n1 > 2 && n2 == 0, "{n1} {n2}");
    assert_eq!(seqs(&pool, &a).await, vec![1, 2]);
    assert!(verify_one(&pool, a.tenant, &journal_key(&a)).await.ok);
    assert!(verify_one(&pool, a.tenant, "audit").await.ok);

    // Automatic: the first live posting chains the history before it.
    posted(&pool, &b, "2026-01-07", "300").await;
    assert_eq!(seqs(&pool, &b).await, vec![1, 2, 3]);
    assert!(verify_one(&pool, b.tenant, &journal_key(&b)).await.ok);
    assert!(verify_one(&pool, b.tenant, "audit").await.ok);
}

/// `cargo test -p atlas-finance --test chain -- --ignored --nocapture`: cost of the chain per posting.
#[sqlx::test(migrations = "../../../database/migrations")]
#[ignore]
async fn cost_per_posting(pool: PgPool) {
    const N: usize = 1000;
    let (on, no) = (world(&pool, "ON").await, world(&pool, "OFF").await);
    let mut drafts = Vec::new();
    for w in [&on, &no] {
        let mut ids = Vec::new();
        for _ in 0..N {
            ids.push(draft(&pool, w, "2026-01-05", "10").await);
        }
        drafts.push(ids);
    }
    let t = Instant::now();
    for id in &drafts[0] {
        post_as(&pool, &on, on.bob, *id).await.unwrap();
    }
    let with = t.elapsed();
    off(
        &pool,
        "ALTER TABLE journal_entries DISABLE TRIGGER je_zchain",
    )
    .await;
    off(
        &pool,
        "ALTER TABLE audit_logs DISABLE TRIGGER audit_logs_chain",
    )
    .await;
    let t = Instant::now();
    for id in &drafts[1] {
        post_as(&pool, &no, no.bob, *id).await.unwrap();
    }
    let without = t.elapsed();
    eprintln!(
        "{N} postings: chain on {:?} ({:.2} ms each), chain off {:?} ({:.2} ms each), added {:.2} ms per posting",
        with,
        with.as_secs_f64() * 1000.0 / N as f64,
        without,
        without.as_secs_f64() * 1000.0 / N as f64,
        (with.as_secs_f64() - without.as_secs_f64()) * 1000.0 / N as f64
    );
    let t = Instant::now();
    let r = verify_one(&pool, on.tenant, &journal_key(&on)).await;
    eprintln!(
        "verify {} rows ok={} in {:?}",
        r.rows_checked,
        r.ok,
        t.elapsed()
    );
}
