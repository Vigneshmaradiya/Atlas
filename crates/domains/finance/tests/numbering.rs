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

// ---- Fiscal years and gapless numbering (ADR 0029) ----
use atlas_finance::fiscal;

/// A second company of the same tenant, with its own chart and a period for January 2026.
async fn add_company(pool: &PgPool, w: &W, name: &str) -> W {
    let a = act(w.alice);
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: name.into() },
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
        tenant: w.tenant,
        company: co.id,
        alice: w.alice,
        bob: w.bob,
        period: p.id,
    }
}

async fn new_period(pool: &PgPool, w: &W, name: &str, from: &str, to: &str) -> Period {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let p = create_period(
        &mut tx,
        &act(w.alice),
        PeriodInput {
            company_id: w.company,
            name: name.into(),
            start_date: date(from),
            end_date: date(to),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    p
}

async fn numbers(pool: &PgPool, w: &W) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT number FROM journal_entries WHERE tenant_id = $1 AND company_id = $2 AND status = 'posted' ORDER BY number",
    )
    .bind(w.tenant)
    .bind(w.company)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn report(pool: &PgPool, w: &W) -> fiscal::NumberingReport {
    let mut c = pool.acquire().await.unwrap();
    fiscal::audit(&mut c, w.tenant, Some(w.company))
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_hundred_concurrent_postings_take_one_to_two_hundred(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (cash, sales) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "4100").await,
    );
    let mut ids = Vec::new();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for _ in 0..200 {
        let e = create(
            &mut tx,
            &act(w.alice),
            entry(
                &w,
                "2026-01-10",
                vec![line(cash, "5", "0"), line(sales, "0", "5")],
            ),
        )
        .await
        .unwrap();
        // A draft holds a placeholder, never a series number.
        assert!(e.header.number.starts_with("DRAFT-"), "{}", e.header.number);
        ids.push(e.header.id);
    }
    tx.commit().await.unwrap();
    assert!(numbers(&pool, &w).await.is_empty(), "drafts use no numbers");
    let mut set = tokio::task::JoinSet::new();
    for id in ids {
        let (pool, tenant, bob) = (pool.clone(), w.tenant, w.bob);
        set.spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            post(&mut tx, &act(bob), id).await.unwrap();
            tx.commit().await.unwrap();
        });
    }
    while let Some(r) = set.join_next().await {
        r.unwrap();
    }
    let got = numbers(&pool, &w).await;
    let want: Vec<String> = (1..=200).map(|n| format!("JE-2026-{n:06}")).collect();
    assert_eq!(got, want);
    let r = report(&pool, &w).await;
    assert!(r.ok, "{r:?}");
    let s = r
        .series
        .iter()
        .find(|s| s.doc_type == "journal_entry")
        .unwrap();
    assert_eq!((s.issued, s.found), (200, 200));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_rolled_back_posting_leaves_no_gap(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (a, b) = (
        draft(&pool, &w, "2026-01-05", "10").await,
        draft(&pool, &w, "2026-01-06", "20").await,
    );
    // The first posting takes a number and then the transaction fails: the counter goes back with it.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = post(&mut tx, &act(w.bob), a).await.unwrap();
    assert_eq!(e.header.number, "JE-2026-000001");
    tx.rollback().await.unwrap();
    // A refused posting (the creator may not post) takes nothing either.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(post(&mut tx, &act(w.alice), a).await.is_err());
    drop(tx);
    post_as(&pool, &w, w.bob, b).await.unwrap();
    post_as(&pool, &w, w.bob, a).await.unwrap();
    assert_eq!(
        numbers(&pool, &w).await,
        vec!["JE-2026-000001", "JE-2026-000002"]
    );
    assert!(report(&pool, &w).await.ok);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn companies_and_years_are_independent_series_and_a_new_year_restarts_at_one(pool: PgPool) {
    let w = world(&pool, "A").await;
    let other = add_company(&pool, &w, "Other").await;
    new_period(&pool, &w, "2027-01", "2027-01-01", "2027-01-31").await;
    let (x1, x2) = (
        draft(&pool, &w, "2026-01-05", "10").await,
        draft(&pool, &w, "2026-01-06", "10").await,
    );
    let y1 = draft(&pool, &w, "2027-01-05", "10").await;
    let o1 = draft(&pool, &other, "2026-01-05", "10").await;
    for id in [x1, y1, x2] {
        post_as(&pool, &w, w.bob, id).await.unwrap();
    }
    post_as(&pool, &other, other.bob, o1).await.unwrap();
    assert_eq!(
        numbers(&pool, &w).await,
        vec!["JE-2026-000001", "JE-2026-000002", "JE-2027-000001"]
    );
    assert_eq!(numbers(&pool, &other).await, vec!["JE-2026-000001"]);
    let r = report(&pool, &w).await;
    assert!(r.ok && r.series.len() == 2, "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_outside_an_open_year_is_refused_with_the_date_and_company(pool: PgPool) {
    let w = world(&pool, "A").await;
    // A period with no fiscal year around it (written directly, as an old data set could hold one).
    sqlx::query(
        "INSERT INTO fiscal_periods (tenant_id, company_id, name, start_date, end_date) VALUES ($1, $2, '2028-03', '2028-03-01', '2028-03-31')",
    )
    .bind(w.tenant)
    .bind(w.company)
    .execute(&pool)
    .await
    .unwrap();
    let id = draft(&pool, &w, "2028-03-05", "10").await;
    let err = post_as(&pool, &w, w.bob, id).await.unwrap_err();
    let ApiError::Conflict(m) = err else {
        panic!("{err:?}")
    };
    assert!(m.contains("2028-03-05") && m.contains("Co"), "{m}");
    // A closed year refuses too, even with its period open again.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let y = fiscal::list_years(&mut tx, Some(w.company))
        .await
        .unwrap()
        .years;
    let y26 = y.iter().find(|y| y.label == "2026").unwrap().id;
    close_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    fiscal::close_year(&mut tx, &act(w.bob), y26).await.unwrap();
    reopen_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    tx.commit().await.unwrap();
    let id = draft(&pool, &w, "2026-01-20", "10").await;
    let ApiError::Conflict(m) = post_as(&pool, &w, w.bob, id).await.unwrap_err() else {
        panic!()
    };
    assert!(m.contains("2026") && m.contains("closed"), "{m}");
    assert!(numbers(&pool, &w).await.is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_year_closes_only_when_its_periods_are_closed_and_reopening_is_audited(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let y = fiscal::list_years(&mut tx, Some(w.company))
        .await
        .unwrap()
        .years;
    assert_eq!((y.len(), y[0].label.as_str(), y[0].periods), (1, "2026", 1));
    let id = y[0].id;
    let err = fiscal::close_year(&mut tx, &act(w.bob), id)
        .await
        .unwrap_err();
    let ApiError::Conflict(m) = err else {
        panic!("{err:?}")
    };
    assert!(m.contains("2026-01"), "{m}");
    close_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    let closed = fiscal::close_year(&mut tx, &act(w.bob), id).await.unwrap();
    assert_eq!(closed.status, "closed");
    assert!(fiscal::close_year(&mut tx, &act(w.bob), id).await.is_err());
    let reopened = fiscal::reopen_year(&mut tx, &act(w.bob), id).await.unwrap();
    assert_eq!(reopened.status, "open");
    // An overlapping year and a taken label are refused; the next year follows on by default.
    let input = |start: Option<&str>, label: Option<&str>| fiscal::FiscalYearInput {
        company_id: w.company,
        label: label.map(Into::into),
        start_date: start.map(date),
        end_date: None,
    };
    assert!(
        fiscal::create_year(&mut tx, &act(w.bob), input(Some("2026-06-01"), Some("X")))
            .await
            .is_err()
    );
    let next = fiscal::create_year(&mut tx, &act(w.bob), input(None, None))
        .await
        .unwrap();
    assert_eq!(
        (next.label.as_str(), next.start_date),
        ("2027", date("2027-01-01"))
    );
    tx.commit().await.unwrap();
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE tenant_id = $1 AND entity_type = 'fiscal_year' ORDER BY created_at, id",
    )
    .bind(w.tenant)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        actions.contains(&"fiscal_year.closed".to_string()),
        "{actions:?}"
    );
    assert!(
        actions.contains(&"fiscal_year.reopened".to_string()),
        "{actions:?}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_numbering_audit_finds_a_gap_a_missing_last_number_and_a_duplicate(pool: PgPool) {
    let w = world(&pool, "A").await;
    for i in 0..4 {
        let id = draft(&pool, &w, "2026-01-05", &format!("{}", 10 + i)).await;
        post_as(&pool, &w, w.bob, id).await.unwrap();
    }
    assert!(report(&pool, &w).await.ok);
    // The owner role with triggers off, the way a person tampering with the database would.
    async fn raw(pool: &PgPool, sql: &str, number: &str) {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
            .bind(number)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let gone = "DELETE FROM journal_lines WHERE entry_id IN (SELECT id FROM journal_entries WHERE number = $1)";
    let del = "DELETE FROM journal_entries WHERE number = $1";
    // The last number removed: only the counter can tell.
    raw(&pool, gone, "JE-2026-000004").await;
    raw(&pool, del, "JE-2026-000004").await;
    let s = report(&pool, &w).await;
    assert!(!s.ok);
    assert_eq!(s.series[0].missing, vec![4]);
    // A number in the middle removed.
    raw(&pool, gone, "JE-2026-000002").await;
    raw(&pool, del, "JE-2026-000002").await;
    assert_eq!(report(&pool, &w).await.series[0].missing, vec![2, 4]);
    // A duplicate the unique constraint cannot see: the same sequence number spelt with another width.
    raw(
        &pool,
        "UPDATE journal_entries SET number = 'JE-2026-0000003' WHERE number = $1",
        "JE-2026-000001",
    )
    .await;
    let s = report(&pool, &w).await;
    let s = &s.series[0];
    assert_eq!(s.duplicates, vec![3]);
    assert_eq!(s.missing, vec![1, 2, 4]);
    assert!(!s.ok);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_posted_entry_number_cannot_be_changed(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = draft(&pool, &w, "2026-01-05", "10").await;
    post_as(&pool, &w, w.bob, id).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE journal_entries SET number = 'JE-2026-000099' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
}

/// Documents numbered before ADR 0029 keep their numbers; the year-aware series starts at 1 beside them.
#[sqlx::test(migrations = false)]
async fn migration_leaves_old_numbers_alone_and_a_legacy_draft_keeps_its_number(pool: PgPool) {
    let all = sqlx::migrate!("../../../database/migrations");
    let mut before = sqlx::migrate!("../../../database/migrations");
    before.migrations = std::borrow::Cow::Owned(
        all.migrations
            .iter()
            .filter(|m| m.version <= 56)
            .cloned()
            .collect(),
    );
    before.run(&pool).await.unwrap();
    // Legacy data written the old way: a posted entry JE-000001 and a draft JE-000002, with the old counter.
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('L') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut users = Vec::new();
    for s in ["alice", "bob"] {
        users.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id")
                .bind(tenant)
                .bind(s)
                .fetch_one(&pool)
                .await
                .unwrap(),
        );
    }
    let company: Uuid = sqlx::query_scalar(
        "INSERT INTO companies (tenant_id, name) VALUES ($1, 'Co') RETURNING id",
    )
    .bind(tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    let period: Uuid = sqlx::query_scalar(
        "INSERT INTO fiscal_periods (tenant_id, company_id, name, start_date, end_date) VALUES ($1, $2, '2026-01', '2026-01-01', '2026-01-31') RETURNING id",
    )
    .bind(tenant)
    .bind(company)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut acct = Vec::new();
    for (code, ty) in [("1100", "asset"), ("4100", "income")] {
        acct.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO accounts (tenant_id, company_id, code, name, account_type, postable) VALUES ($1, $2, $3, $3, $4, true) RETURNING id")
                .bind(tenant)
                .bind(company)
                .bind(code)
                .bind(ty)
                .fetch_one(&pool)
                .await
                .unwrap(),
        );
    }
    let mut je = Vec::new();
    for n in ["JE-000001", "JE-000002"] {
        // Header and lines in one transaction: the balance check runs at commit.
        let mut tx = pool.begin().await.unwrap();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, created_by) VALUES ($1, $2, $3, '2026-01-10', 'EUR', $4) RETURNING id",
        )
        .bind(tenant)
        .bind(company)
        .bind(n)
        .bind(users[0])
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        for (i, (a, dr, cr)) in [(acct[0], 7, 0), (acct[1], 0, 7)].into_iter().enumerate() {
            sqlx::query("INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit) VALUES ($1, $2, $3, $4, $5, $6)")
                .bind(tenant)
                .bind(id)
                .bind(i as i32 + 1)
                .bind(a)
                .bind(Decimal::from(dr))
                .bind(Decimal::from(cr))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        je.push(id);
    }
    sqlx::query("UPDATE journal_entries SET status = 'posted', period_id = $2, posted_by = $3, posted_at = now() WHERE id = $1")
        .bind(je[0])
        .bind(period)
        .bind(users[1])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO document_sequences (tenant_id, company_id, doc_type, last_value) VALUES ($1, $2, 'journal_entry', 2)")
        .bind(tenant)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();

    // The migration under test.
    all.run(&pool).await.unwrap();

    let nums: Vec<String> =
        sqlx::query_scalar("SELECT number FROM journal_entries ORDER BY number")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(nums, vec!["JE-000001", "JE-000002"]);
    let seq: (i64, Option<Uuid>) = sqlx::query_as(
        "SELECT last_value, fiscal_year_id FROM document_sequences WHERE doc_type = 'journal_entry'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(seq, (2, None), "the old counter row is untouched");
    // The existing period joined a fiscal year made for it.
    let linked: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT y.label, p.fiscal_year_id FROM fiscal_periods p JOIN fiscal_years y ON y.id = p.fiscal_year_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(linked.0, "2026");
    // Posting the legacy draft keeps JE-000002; a new draft gets the first year-aware number.
    let w = W {
        tenant,
        company,
        alice: users[0],
        bob: users[1],
        period,
    };
    let e = post_as(&pool, &w, w.bob, je[1]).await.unwrap();
    assert_eq!(e.header.number, "JE-000002");
    let fresh = draft(&pool, &w, "2026-01-11", "9").await;
    let e = post_as(&pool, &w, w.bob, fresh).await.unwrap();
    assert_eq!(e.header.number, "JE-2026-000001");
    let r = report(&pool, &w).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(r.legacy["journal_entry"], 2);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_first_period_creates_the_year_of_the_organisations_start_month(pool: PgPool) {
    // An April-to-March organisation: its first period must not fix a calendar year for good.
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &act(w.alice),
        atlas_organisation::NewCompany {
            name: "April Co".into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let other = W {
        tenant: w.tenant,
        company: co.id,
        alice: w.alice,
        bob: w.bob,
        period: Uuid::nil(),
    };
    sqlx::query("INSERT INTO tenant_setup (tenant_id, organisation_name, company_id, country, currency, fiscal_year_start_month, industry_pack, pack_version, applied_by) VALUES ($1, 'A', $2, 'IN', 'INR', 4, 'general', 1, $3)")
        .bind(w.tenant)
        .bind(other.company)
        .bind(w.alice)
        .execute(&pool)
        .await
        .unwrap();
    new_period(&pool, &other, "2026-04", "2026-04-01", "2026-04-30").await;
    new_period(&pool, &other, "2027-02", "2027-02-01", "2027-02-28").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let y = fiscal::list_years(&mut tx, Some(other.company))
        .await
        .unwrap();
    assert_eq!(y.years.len(), 1, "{y:?}");
    assert_eq!(
        (
            y.years[0].label.as_str(),
            y.years[0].start_date,
            y.years[0].end_date,
            y.years[0].periods
        ),
        ("2026-27", date("2026-04-01"), date("2027-03-31"), 2)
    );
    // A period across the year boundary is refused.
    let err = create_period(
        &mut tx,
        &act(w.alice),
        PeriodInput {
            company_id: other.company,
            name: "x".into(),
            start_date: date("2027-03-15"),
            end_date: date("2027-04-15"),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)), "{err:?}");
}
