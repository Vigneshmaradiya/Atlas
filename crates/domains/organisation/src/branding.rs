//! Branding of an organisation (ADR 0044): the identity printed on documents, the logo, and the legal text per document
//! type. Callers pass a connection already inside a tenant transaction, so RLS scopes every query.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use utoipa::ToSchema;
use uuid::Uuid;

/// The largest logo accepted, in bytes.
pub const MAX_LOGO_BYTES: usize = 512 * 1024;
/// Document types that can carry their own legal text (terms, payment details, a disclaimer).
pub const DOC_TYPES: &[&str] = &[
    "purchase_order",
    "quotation",
    "sales_order",
    "delivery",
    "customer_invoice",
    "supplier_invoice",
    "journal_entry",
    "production_order",
    "customer_statement",
];

#[derive(Debug, Serialize, ToSchema)]
pub struct Branding {
    pub legal_name: String,
    /// Up to 6 lines.
    pub address_lines: Vec<String>,
    pub tax_number: String,
    pub footer_text: String,
    /// `#rrggbb`.
    pub accent_colour: String,
    pub show_logo_in_shell: bool,
    pub has_logo: bool,
    pub logo_content_type: Option<String>,
    /// Legal text per document type; a type with none is absent.
    pub doc_texts: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BrandingInput {
    /// Up to 200 characters; empty means "use the organisation name".
    pub legal_name: String,
    /// Up to 6 lines of 120 characters; blank lines are dropped.
    pub address_lines: Vec<String>,
    /// Up to 100 characters (GSTIN, VAT number, company registration).
    pub tax_number: String,
    /// Up to 500 characters, printed at the foot of every document.
    pub footer_text: String,
    /// `#rrggbb`.
    pub accent_colour: String,
    pub show_logo_in_shell: bool,
    /// Legal text by document type (up to 2000 characters). A blank value removes that type's text; types not
    /// listed are left as they are.
    pub doc_texts: BTreeMap<String, String>,
}

fn short(raw: &str, what: &str, max: usize) -> Result<String, ApiError> {
    let v = raw.trim();
    if v.chars().count() > max {
        return Err(ApiError::Validation(format!(
            "{what} must be at most {max} characters"
        )));
    }
    Ok(v.to_owned())
}

type Row = (String, String, String, String, String, bool);

pub async fn get(c: &mut PgConnection) -> Result<Branding, ApiError> {
    let row: Option<Row> = sqlx::query_as(
        "SELECT legal_name, address_lines, tax_number, footer_text, accent_colour, show_logo_in_shell FROM branding",
    )
    .fetch_optional(&mut *c)
    .await?;
    let (legal_name, addr, tax_number, footer_text, accent_colour, show) = row.unwrap_or((
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        "#1f4e79".into(),
        false,
    ));
    let logo: Option<String> = sqlx::query_scalar("SELECT content_type FROM branding_logos")
        .fetch_optional(&mut *c)
        .await?;
    let texts: Vec<(String, String)> =
        sqlx::query_as("SELECT doc_type, body FROM branding_doc_texts")
            .fetch_all(&mut *c)
            .await?;
    Ok(Branding {
        legal_name,
        address_lines: addr
            .lines()
            .map(str::to_owned)
            .filter(|l| !l.is_empty())
            .collect(),
        tax_number,
        footer_text,
        accent_colour,
        show_logo_in_shell: show,
        has_logo: logo.is_some(),
        logo_content_type: logo,
        doc_texts: texts.into_iter().collect(),
    })
}

async fn audit(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    action: &str,
    detail: serde_json::Value,
) -> Result<(), ApiError> {
    let tenant: Uuid =
        sqlx::query_scalar("SELECT NULLIF(current_setting('app.tenant_id', true), '')::uuid")
            .fetch_one(&mut *c)
            .await?;
    actor.record(c, action, "branding", tenant, detail).await?;
    Ok(())
}

pub async fn put(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: BrandingInput,
) -> Result<Branding, ApiError> {
    let legal_name = short(&input.legal_name, "legal name", 200)?;
    let tax_number = short(&input.tax_number, "tax number", 100)?;
    let footer_text = short(&input.footer_text, "footer text", 500)?;
    let mut lines = Vec::new();
    for l in input
        .address_lines
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
    {
        lines.push(short(l, "an address line", 120)?);
    }
    if lines.len() > 6 {
        return Err(ApiError::Validation("at most 6 address lines".into()));
    }
    let colour = input.accent_colour.trim().to_ascii_lowercase();
    let b = colour.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(ApiError::Validation(
            "accent colour must look like #1f4e79".into(),
        ));
    }
    let mut texts = Vec::new();
    for (doc_type, body) in &input.doc_texts {
        if !DOC_TYPES.contains(&doc_type.as_str()) {
            return Err(ApiError::Validation(format!(
                "unknown document type {doc_type}"
            )));
        }
        texts.push((doc_type.as_str(), short(body, "document text", 2000)?));
    }
    sqlx::query(
        "INSERT INTO branding (tenant_id, legal_name, address_lines, tax_number, footer_text, accent_colour, show_logo_in_shell, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (tenant_id) DO UPDATE SET legal_name = $1, address_lines = $2, tax_number = $3, footer_text = $4,
           accent_colour = $5, show_logo_in_shell = $6, updated_by = $7, updated_at = now()",
    )
    .bind(&legal_name)
    .bind(lines.join("\n"))
    .bind(&tax_number)
    .bind(&footer_text)
    .bind(&colour)
    .bind(input.show_logo_in_shell)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    for (doc_type, body) in &texts {
        if body.is_empty() {
            sqlx::query("DELETE FROM branding_doc_texts WHERE doc_type = $1")
                .bind(doc_type)
                .execute(&mut *c)
                .await?;
        } else {
            sqlx::query(
                "INSERT INTO branding_doc_texts (tenant_id, doc_type, body, updated_by)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
                 ON CONFLICT (tenant_id, doc_type) DO UPDATE SET body = $2, updated_by = $3, updated_at = now()",
            )
            .bind(doc_type)
            .bind(body)
            .bind(actor.user_id)
            .execute(&mut *c)
            .await?;
        }
    }
    let types: Vec<&str> = texts.iter().map(|t| t.0).collect();
    audit(
        c,
        actor,
        "branding.updated",
        serde_json::json!({ "legal_name": legal_name, "accent_colour": colour, "doc_types": types }),
    )
    .await?;
    get(c).await
}

/// The image type of `bytes` from its content, never from what the client claims. PNG, JPEG, WebP and SVG only.
/// SVG can carry script, so it is rejected (not cleaned) when it has any active content or an outside reference.
pub fn sniff_logo(bytes: &[u8]) -> Result<&'static str, ApiError> {
    if bytes.is_empty() {
        return Err(ApiError::Validation("the logo is empty".into()));
    }
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(ApiError::Validation(
            "the logo must be at most 512 KB".into(),
        ));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Ok("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok("image/jpeg");
    }
    if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok("image/webp");
    }
    let bad =
        || ApiError::Validation("the logo must be a PNG, JPEG, WebP or plain SVG image".into());
    let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
    let lower = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    let starts = ["<svg", "<?xml", "<!--", "<!doctype svg"];
    if !starts.iter().any(|s| lower.starts_with(s)) || !lower.contains("<svg") {
        return Err(bad());
    }
    const BANNED: &[&str] = &[
        "<script",
        "<foreignobject",
        "<iframe",
        "<embed",
        "<object",
        "<!entity",
        "javascript:",
        "data:",
        "@import",
        "<animate",
        "<set ",
    ];
    if BANNED.iter().any(|b| lower.contains(b))
        || has_event_handler(&lower)
        || has_outside_href(&lower)
    {
        return Err(ApiError::Validation(
            "the SVG has scripts or outside references; export a plain SVG".into(),
        ));
    }
    Ok("image/svg+xml")
}

/// An attribute like ` onload=` or `"onclick ="` (lower-cased input).
fn has_event_handler(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while let Some(p) = s[i..].find("on") {
        let at = i + p;
        i = at + 2;
        if at == 0 || !(b[at - 1].is_ascii_whitespace() || matches!(b[at - 1], b'"' | b'\'' | b'/'))
        {
            continue;
        }
        let mut j = at + 2;
        while j < b.len() && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        let name_end = j;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if name_end > at + 2 && j < b.len() && b[j] == b'=' {
            return true;
        }
    }
    false
}

/// Any `href` (also `xlink:href`) that does not point inside the file (`#id`).
fn has_outside_href(s: &str) -> bool {
    let mut i = 0;
    while let Some(p) = s[i..].find("href") {
        i += p + 4;
        let Some(rest) = s[i..].trim_start().strip_prefix('=') else {
            continue;
        };
        if !rest
            .trim_start()
            .trim_start_matches(['"', '\''])
            .starts_with('#')
        {
            return true;
        }
    }
    false
}

pub async fn set_logo(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    bytes: &[u8],
) -> Result<Branding, ApiError> {
    let kind = sniff_logo(bytes)?;
    sqlx::query(
        "INSERT INTO branding_logos (tenant_id, content_type, bytes, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
         ON CONFLICT (tenant_id) DO UPDATE SET content_type = $1, bytes = $2, updated_by = $3, updated_at = now()",
    )
    .bind(kind)
    .bind(bytes)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    audit(
        c,
        actor,
        "branding.logo_set",
        serde_json::json!({ "content_type": kind, "size": bytes.len() }),
    )
    .await?;
    get(c).await
}

pub async fn remove_logo(c: &mut PgConnection, actor: &Actor<'_>) -> Result<Branding, ApiError> {
    let n = sqlx::query("DELETE FROM branding_logos")
        .execute(&mut *c)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("logo"));
    }
    audit(c, actor, "branding.logo_removed", serde_json::json!({})).await?;
    get(c).await
}

/// The stored logo: its content type and bytes.
pub async fn logo(c: &mut PgConnection) -> Result<(String, Vec<u8>), ApiError> {
    sqlx::query_as("SELECT content_type, bytes FROM branding_logos")
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("logo"))
}
