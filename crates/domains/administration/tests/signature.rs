use atlas_administration::signature::*;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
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

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

#[test]
fn only_png_and_jpeg_up_to_200_kb_are_accepted() {
    assert_eq!(sniff_signature(PNG).unwrap(), "image/png");
    assert_eq!(
        sniff_signature(&[0xFF, 0xD8, 0xFF, 0xE0, 0]).unwrap(),
        "image/jpeg"
    );
    for bad in [
        &b""[..],
        b"GIF89a....",
        b"RIFF\x01\x00\x00\x00WEBPVP8 ",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        b"%PDF-1.4",
    ] {
        assert!(matches!(sniff_signature(bad), Err(ApiError::Validation(_))));
    }
    let mut big = PNG.to_vec();
    big.resize(MAX_SIGNATURE_BYTES + 1, 0);
    assert!(matches!(
        sniff_signature(&big),
        Err(ApiError::Validation(_))
    ));
    big.truncate(MAX_SIGNATURE_BYTES);
    assert!(sniff_signature(&big).is_ok());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_signature_is_own_audited_removable_and_isolated(pool: PgPool) {
    let ((ta, ua), (tb, ub)) = (world(&pool, "A").await, world(&pool, "B").await);
    // A second person in tenant A, to show that setting one's own never touches another's.
    let ua2: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'A2') RETURNING id",
    )
    .bind(ta)
    .fetch_one(&pool)
    .await
    .unwrap();
    let act = |u| Actor {
        user_id: u,
        request_id: "r",
    };

    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    assert!(get(&mut tx, ua).await.unwrap().is_none());
    assert!(matches!(
        remove_own(&mut tx, &act(ua)).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        set_own(&mut tx, &act(ua), b"GIF89a....").await,
        Err(ApiError::Validation(_))
    ));
    set_own(&mut tx, &act(ua), PNG).await.unwrap();
    // Replacing keeps one row.
    set_own(&mut tx, &act(ua), &[0xFF, 0xD8, 0xFF, 0xE0, 1])
        .await
        .unwrap();
    let (kind, _) = get(&mut tx, ua).await.unwrap().unwrap();
    assert_eq!(kind, "image/jpeg");
    assert!(get(&mut tx, ua2).await.unwrap().is_none());
    tx.commit().await.unwrap();

    // Tenant B cannot see A's row, even by id.
    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    assert!(get(&mut tx, ua).await.unwrap().is_none());
    set_own(&mut tx, &act(ub), PNG).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    assert!(get(&mut tx, ub).await.unwrap().is_none());
    remove_own(&mut tx, &act(ua)).await.unwrap();
    assert!(get(&mut tx, ua).await.unwrap().is_none());
    tx.commit().await.unwrap();

    // Set and removal are in the audit trail, with no image bytes in it.
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE tenant_id = $1 AND action LIKE 'user.signature_%' ORDER BY action",
    )
    .bind(ta)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        actions,
        [
            "user.signature_removed",
            "user.signature_set",
            "user.signature_set"
        ]
    );
}

async fn extra_user(pool: &PgPool, tenant: Uuid, subject: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, display_name) VALUES ($1, 'iss', $2, $2) RETURNING id",
    )
    .bind(tenant)
    .bind(subject)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[test]
fn document_kinds_map_to_their_read_permission() {
    assert_eq!(
        DocKind::parse("journal").unwrap().read_permission(),
        "finance.read"
    );
    assert_eq!(
        DocKind::parse("stock-count").unwrap().read_permission(),
        "stock.read"
    );
    assert!(DocKind::parse("purchase-orders").is_none());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn signers_are_the_people_in_the_record_with_their_images_flagged_and_only_in_their_tenant(
    pool: PgPool,
) {
    let ((ta, counter), (tb, _)) = (world(&pool, "A").await, world(&pool, "B").await);
    let poster = extra_user(&pool, ta, "poster").await;
    let company: Uuid = sqlx::query_scalar(
        "INSERT INTO companies (tenant_id, name) VALUES ($1, 'Acme') RETURNING id",
    )
    .bind(ta)
    .fetch_one(&pool)
    .await
    .unwrap();
    let wh: Uuid = sqlx::query_scalar("INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES ($1, $2, 'W1', 'Main') RETURNING id")
        .bind(ta).bind(company).fetch_one(&pool).await.unwrap();
    let count = |status: &'static str, posted: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            let n = format!("SC-{status}");
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO stock_counts (tenant_id, number, status, company_id, warehouse_id, created_by, posted_by, posted_at)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, CASE WHEN $7::uuid IS NULL THEN NULL ELSE now() END) RETURNING id",
            )
            .bind(ta).bind(n).bind(status).bind(company).bind(wh).bind(counter).bind(posted)
            .fetch_one(&pool).await.unwrap()
        }
    };
    let open = count("open", None).await;
    let done = count("posted", Some(poster)).await;
    // The poster has a signature image and a role; the counter has neither.
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'Stock keeper') RETURNING id",
    )
    .bind(ta)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(ta)
        .bind(poster)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    set_own(
        &mut tx,
        &Actor {
            user_id: poster,
            request_id: "r",
        },
        PNG,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    // Nothing posted yet: only the counter, as the preparer, and no approval is implied.
    let s = document_signers(&mut tx, DocKind::StockCount, open)
        .await
        .unwrap()
        .signers;
    assert_eq!(s.len(), 1);
    assert_eq!(
        (s[0].user_id, s[0].action.as_str(), s[0].has_signature),
        (counter, "prepared", false)
    );
    // Posted: the poster follows with the role and the flag, never the image itself.
    let s = document_signers(&mut tx, DocKind::StockCount, done)
        .await
        .unwrap()
        .signers;
    assert_eq!(
        s.iter().map(|x| x.action.as_str()).collect::<Vec<_>>(),
        ["prepared", "posted"]
    );
    assert_eq!(
        (s[1].user_id, s[1].roles.clone(), s[1].has_signature),
        (poster, vec!["Stock keeper".to_string()], true)
    );
    // A different kind of document with the same id does not exist.
    assert!(matches!(
        document_signers(&mut tx, DocKind::Journal, done).await,
        Err(ApiError::NotFound(_))
    ));
    tx.commit().await.unwrap();

    // Another tenant cannot read this document's signers.
    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    assert!(matches!(
        document_signers(&mut tx, DocKind::StockCount, done).await,
        Err(ApiError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_reversal_names_its_reverser_on_both_entries(pool: PgPool) {
    let (t, author) = world(&pool, "A").await;
    let reverser = extra_user(&pool, t, "reverser").await;
    let company: Uuid = sqlx::query_scalar(
        "INSERT INTO companies (tenant_id, name) VALUES ($1, 'Acme') RETURNING id",
    )
    .bind(t)
    .fetch_one(&pool)
    .await
    .unwrap();
    let entry = |n: &'static str, by: Uuid, reverses: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, created_by, reverses_id)
                 VALUES ($1, $2, $3, current_date, 'INR', $4, $5) RETURNING id",
            )
            .bind(t).bind(company).bind(n).bind(by).bind(reverses)
            .fetch_one(&pool).await.unwrap()
        }
    };
    let original = entry("JE-1", author, None).await;
    let reversal = entry("JE-2", reverser, Some(original)).await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let on_original = document_signers(&mut tx, DocKind::Journal, original)
        .await
        .unwrap()
        .signers;
    assert_eq!(
        on_original
            .iter()
            .map(|x| (x.user_id, x.action.as_str()))
            .collect::<Vec<_>>(),
        [(author, "prepared"), (reverser, "reversed")]
    );
    let on_reversal = document_signers(&mut tx, DocKind::Journal, reversal)
        .await
        .unwrap()
        .signers;
    assert_eq!(
        on_reversal
            .iter()
            .map(|x| (x.user_id, x.action.as_str()))
            .collect::<Vec<_>>(),
        [(reverser, "prepared"), (reverser, "reversed")]
    );
}
