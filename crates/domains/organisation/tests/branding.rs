use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_organisation::branding::*;
use sqlx::PgPool;
use std::collections::BTreeMap;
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

fn input() -> BrandingInput {
    BrandingInput {
        legal_name: " Acme Pvt Ltd ".into(),
        address_lines: vec!["1 Main Road".into(), "  ".into(), "Chennai".into()],
        tax_number: "GSTIN 33AAAAA0000A1Z5".into(),
        footer_text: "Thank you".into(),
        accent_colour: "#1F4E79".into(),
        show_logo_in_shell: true,
        doc_texts: BTreeMap::from([("customer_invoice".into(), "Pay within 30 days".into())]),
    }
}

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

#[test]
fn logo_sniffing_reads_content_and_limits_size() {
    assert_eq!(sniff_logo(PNG).unwrap(), "image/png");
    assert_eq!(
        sniff_logo(&[0xFF, 0xD8, 0xFF, 0xE0, 0]).unwrap(),
        "image/jpeg"
    );
    assert_eq!(
        sniff_logo(b"RIFF\x01\x00\x00\x00WEBPVP8 ").unwrap(),
        "image/webp"
    );
    assert_eq!(
        sniff_logo(b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>").unwrap(),
        "image/svg+xml"
    );
    assert_eq!(
        sniff_logo(b"<svg><use href=\"#a\"/></svg>").unwrap(),
        "image/svg+xml"
    );
    for bad in [
        &b""[..],
        b"GIF89a....",
        b"%PDF-1.4",
        b"<html><svg></svg></html>",
        b"<svg><script>alert(1)</script></svg>",
        b"<svg onload=\"x()\"></svg>",
        b"<svg><rect onclick = 'x()'/></svg>",
        b"<svg><a xlink:href=\"https://evil.example\"/></svg>",
        b"<svg><image href=\"data:image/png;base64,AA\"/></svg>",
        b"<svg><foreignObject/></svg>",
        b"<!DOCTYPE svg [<!ENTITY x \"y\">]><svg/>",
    ] {
        assert!(
            matches!(sniff_logo(bad), Err(ApiError::Validation(_))),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
    // The size limit applies to genuine images too.
    let mut big = PNG.to_vec();
    big.resize(MAX_LOGO_BYTES + 1, 0);
    assert!(matches!(sniff_logo(&big), Err(ApiError::Validation(_))));
    big.truncate(MAX_LOGO_BYTES);
    assert!(sniff_logo(&big).is_ok());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn branding_is_validated_audited_and_isolated(pool: PgPool) {
    let ((ta, ua), (tb, ub)) = (world(&pool, "A").await, world(&pool, "B").await);
    let act_a = Actor {
        user_id: ua,
        request_id: "r",
    };
    let act_b = Actor {
        user_id: ub,
        request_id: "r",
    };

    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    // Defaults before anything is set.
    let d = get(&mut tx).await.unwrap();
    assert_eq!(
        (d.legal_name.as_str(), d.has_logo, d.accent_colour.as_str()),
        ("", false, "#1f4e79")
    );

    let b = put(&mut tx, &act_a, input()).await.unwrap();
    assert_eq!(b.legal_name, "Acme Pvt Ltd");
    assert_eq!(b.address_lines, ["1 Main Road", "Chennai"]);
    assert_eq!(b.accent_colour, "#1f4e79");
    assert_eq!(b.doc_texts["customer_invoice"], "Pay within 30 days");

    // Invalid input.
    let mut bad = input();
    bad.accent_colour = "blue".into();
    assert!(matches!(
        put(&mut tx, &act_a, bad).await,
        Err(ApiError::Validation(_))
    ));
    let mut bad = input();
    bad.doc_texts = BTreeMap::from([("nonsense".into(), "x".into())]);
    assert!(matches!(
        put(&mut tx, &act_a, bad).await,
        Err(ApiError::Validation(_))
    ));
    let mut bad = input();
    bad.address_lines = vec!["x".into(); 7];
    assert!(matches!(
        put(&mut tx, &act_a, bad).await,
        Err(ApiError::Validation(_))
    ));

    // A blank text removes that type's text; omitted types stay.
    let mut upd = input();
    upd.doc_texts = BTreeMap::from([
        ("quotation".into(), "Valid 30 days".into()),
        ("customer_invoice".into(), " ".into()),
    ]);
    let b = put(&mut tx, &act_a, upd).await.unwrap();
    assert_eq!(b.doc_texts.keys().collect::<Vec<_>>(), ["quotation"]);

    // Logo: stored, replaced, bad one rejected and leaves the old one.
    assert!(matches!(
        remove_logo(&mut tx, &act_a).await,
        Err(ApiError::NotFound(_))
    ));
    let b = set_logo(&mut tx, &act_a, PNG).await.unwrap();
    assert_eq!(b.logo_content_type.as_deref(), Some("image/png"));
    assert!(set_logo(&mut tx, &act_a, b"<svg onload=\"x\"/>")
        .await
        .is_err());
    assert_eq!(logo(&mut tx).await.unwrap().0, "image/png");
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action LIKE 'branding.%'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(n, 3); // two updates, one logo set (the rejected one wrote nothing)
    tx.commit().await.unwrap();

    // Tenant B sees none of it and cannot reach A's rows.
    let mut tx = begin_tenant(&pool, tb).await.unwrap();
    let d = get(&mut tx).await.unwrap();
    assert_eq!(
        (d.legal_name.as_str(), d.has_logo, d.doc_texts.len()),
        ("", false, 0)
    );
    assert!(matches!(logo(&mut tx).await, Err(ApiError::NotFound(_))));
    let rows: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM branding) + (SELECT count(*) FROM branding_logos) + (SELECT count(*) FROM branding_doc_texts)")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    put(&mut tx, &act_b, input()).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    assert_eq!(
        get(&mut tx)
            .await
            .unwrap()
            .doc_texts
            .keys()
            .collect::<Vec<_>>(),
        ["quotation"]
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn branding_permissions_are_seeded(pool: PgPool) {
    let (t, _) = world(&pool, "A").await;
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    let has = |role: &'static str, perm: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM role_permissions rp JOIN roles r ON r.tenant_id = rp.tenant_id AND r.id = rp.role_id WHERE r.tenant_id = $1 AND r.name = $2 AND rp.permission_code = $3)")
                .bind(t).bind(role).bind(perm).fetch_one(&pool).await.unwrap()
        }
    };
    assert!(has("admin", "branding.write").await);
    assert!(has("viewer", "branding.read").await);
    assert!(!has("viewer", "branding.write").await);
    assert!(!has("accountant", "branding.write").await);
    // Earlier grants survive the redefinition.
    assert!(has("production_planner", "production_order.complete").await);
    assert!(has("accountant", "posting_rule.write").await);
}
