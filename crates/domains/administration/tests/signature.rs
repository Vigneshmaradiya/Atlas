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
