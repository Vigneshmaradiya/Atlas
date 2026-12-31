//! Organisations as seen before anyone is signed in (ADR 0022): slug rules, the public face of an organisation (name, slug,
//! whether it has a logo), host -> organisation, and the DNS proof for custom domains. Lookups here use the owner pool on
//! purpose, like sign-in: each is keyed on a unique value and returns only public columns. Nothing here authorises anything.
use sqlx::PgPool;
use std::time::Duration;

/// Names no organisation may take as a subdomain. Kept equal to the SQL function `atlas_slug_reserved` (a test checks it).
pub const RESERVED: &[&str] = &[
    "www",
    "app",
    "api",
    "admin",
    "administrator",
    "id",
    "login",
    "logout",
    "signin",
    "signup",
    "register",
    "static",
    "assets",
    "cdn",
    "files",
    "mail",
    "email",
    "smtp",
    "imap",
    "ftp",
    "ns1",
    "ns2",
    "root",
    "support",
    "help",
    "status",
    "docs",
    "blog",
    "billing",
    "dev",
    "staging",
    "test",
    "demo",
    "atlas",
    "auth",
    "sso",
    "keycloak",
    "web",
    "localhost",
    "internal",
    "system",
    "public",
    "private",
    "secure",
    "account",
    "accounts",
    "dashboard",
    "console",
];

/// A slug is 3 to 40 characters of `a-z 0-9 -`, starting and ending with a letter or digit, and not reserved.
/// Returns it lower-cased and trimmed, or a message that is safe to show.
pub fn validate_slug(raw: &str) -> Result<String, String> {
    let s = raw.trim().to_lowercase();
    let edge = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if !(3..=40).contains(&s.len()) {
        return Err("the address must be 3 to 40 characters".into());
    }
    if !s.chars().all(|c| edge(c) || c == '-') {
        return Err("use only lowercase letters, digits and hyphens in the address".into());
    }
    if !s.starts_with(edge) || !s.ends_with(edge) {
        return Err("the address must start and end with a letter or digit".into());
    }
    if RESERVED.contains(&s.as_str()) {
        return Err("that address is reserved; choose another".into());
    }
    Ok(s)
}

/// A slug proposed from an organisation name: lowercase, runs of other characters become one hyphen, cut to 40.
/// May still be taken or too short; the caller checks availability.
pub fn suggest_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let cut: String = out.chars().take(40).collect();
    cut.trim_matches('-').to_owned()
}

/// The host part of what a browser says it is on (`Acme.localhost:5173` -> `acme.localhost`). None when it is not a plain name.
pub fn normalise_host(raw: &str) -> Option<String> {
    let h = raw.trim().to_lowercase();
    let h = h.split(':').next().unwrap_or("").trim_end_matches('.');
    let ok = !h.is_empty()
        && h.len() <= 253
        && h.split('.').all(|l| {
            (1..=63).contains(&l.len()) && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    ok.then(|| h.to_owned())
}

/// A custom domain an administrator may claim: a real name with at least one dot, not an IP address, not `localhost`, and not
/// under the installation's own base domain (those belong to slugs).
pub fn validate_domain(raw: &str, base: Option<&str>) -> Result<String, String> {
    let d = normalise_host(raw)
        .filter(|_| !raw.contains(':') && !raw.contains('/'))
        .ok_or("enter a domain name such as erp.example.com")?;
    let tld = d.rsplit('.').next().unwrap_or("");
    if !d.contains('.')
        || d.len() < 4
        || tld.chars().all(|c| c.is_ascii_digit())
        || tld == "localhost"
    {
        return Err("enter a domain name such as erp.example.com".into());
    }
    if let Some(b) = base.filter(|b| !b.is_empty()) {
        if d == b || d.ends_with(&format!(".{b}")) {
            return Err("addresses under this installation's own domain are set with the organisation's address, not as a custom domain".into());
        }
    }
    Ok(d)
}

/// The slug a host stands for: `acme.example.com` under base `example.com` is `acme`. One label only.
pub fn slug_of_host(host: &str, base: &str) -> Option<String> {
    let rest = host.strip_suffix(base)?.strip_suffix('.')?;
    (!rest.contains('.')).then(|| rest.to_owned())
}

/// What anyone may know about an organisation before signing in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicOrg {
    pub name: String,
    pub slug: String,
    pub has_logo: bool,
}

type Db<T> = std::result::Result<T, sqlx::Error>;

pub async fn slug_available(pool: &PgPool, slug: &str) -> Db<bool> {
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tenants WHERE slug = $1)")
        .bind(slug)
        .fetch_one(pool)
        .await?;
    Ok(!taken)
}

const PUBLIC: &str = "SELECT t.name, t.slug, EXISTS (SELECT 1 FROM branding_logos l WHERE l.tenant_id = t.id) AS has_logo FROM tenants t";
const LIVE: &str = "t.deleted_at IS NULL";

async fn by_slug(pool: &PgPool, slug: &str) -> Db<Option<PublicOrg>> {
    let row: Option<(String, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{PUBLIC} WHERE t.slug = $1 AND {LIVE}"
    )))
    .bind(slug)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(name, slug, has_logo)| PublicOrg {
        name,
        slug,
        has_logo,
    }))
}

/// Host -> organisation, for the sign-in page only. `<slug>.<base>` or a *verified* custom domain; anything else is None.
pub async fn resolve_host(pool: &PgPool, host: &str, base: Option<&str>) -> Db<Option<PublicOrg>> {
    let Some(host) = normalise_host(host) else {
        return Ok(None);
    };
    if let Some(slug) = base.and_then(|b| slug_of_host(&host, b)) {
        return by_slug(pool, &slug).await;
    }
    let row: Option<(String, String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{PUBLIC} JOIN tenant_domains d ON d.tenant_id = t.id WHERE d.domain = $1 AND d.verified_at IS NOT NULL AND t.slug IS NOT NULL AND {LIVE}"
    )))
    .bind(&host)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(name, slug, has_logo)| PublicOrg {
        name,
        slug,
        has_logo,
    }))
}

/// The logo of the organisation with this slug, for its sign-in page: (content type, bytes).
pub async fn public_logo(pool: &PgPool, slug: &str) -> Db<Option<(String, Vec<u8>)>> {
    sqlx::query_as("SELECT l.content_type, l.bytes FROM branding_logos l JOIN tenants t ON t.id = l.tenant_id WHERE t.slug = $1 AND t.deleted_at IS NULL")
        .bind(slug)
        .fetch_optional(pool)
        .await
}

/// Whether Caddy may obtain a certificate for `host` (on-demand TLS `ask`): the main host, a known slug under the base domain,
/// or a verified custom domain.
pub async fn host_allowed(
    pool: &PgPool,
    host: &str,
    base: Option<&str>,
    main_host: Option<&str>,
) -> Db<bool> {
    let Some(host) = normalise_host(host) else {
        return Ok(false);
    };
    if main_host.is_some_and(|m| m == host) || base.is_some_and(|b| b == host) {
        return Ok(true);
    }
    Ok(resolve_host(pool, &host, base).await?.is_some())
}

/// Reads `_atlas-verify.<domain>` over DNS-over-HTTPS (ADR 0022) and says whether any TXT value equals `token`.
/// `doh` is the JSON endpoint (default Cloudflare's); only the record name is sent. Errors are safe to show.
pub async fn dns_txt_has(doh: &str, domain: &str, token: &str) -> Result<bool, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let res = client
        // The domain is a validated host name (letters, digits, dots, hyphens), so it needs no escaping.
        .get(format!("{doh}?name=_atlas-verify.{domain}&type=TXT"))
        .header("accept", "application/dns-json")
        .send()
        .await
        .map_err(|_| "could not reach the DNS lookup service; try again, or ask the operator to verify the domain".to_string())?;
    if !res.status().is_success() {
        return Err("the DNS lookup service refused the request; try again later".into());
    }
    let body: serde_json::Value = res
        .json()
        .await
        .map_err(|_| "the DNS lookup service answered something unexpected".to_string())?;
    Ok(txt_values(&body).iter().any(|v| v == token))
}

/// The TXT strings in a DoH JSON answer (type 16), quotes removed.
fn txt_values(body: &serde_json::Value) -> Vec<String> {
    body["Answer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["type"] == 16)
        .filter_map(|a| a["data"].as_str())
        .map(|d| d.trim().trim_matches('"').replace("\" \"", ""))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_rules() {
        assert_eq!(validate_slug(" Acme-Corp ").unwrap(), "acme-corp");
        for bad in [
            "ab",
            "-acme",
            "acme-",
            "ac me",
            "acme_inc",
            "www",
            "API",
            "a".repeat(41).as_str(),
            "ünï",
        ] {
            assert!(validate_slug(bad).is_err(), "{bad} should be refused");
        }
        assert!(validate_slug(&"a".repeat(40)).is_ok());
    }

    #[test]
    fn slug_is_suggested_from_a_name() {
        assert_eq!(suggest_slug("Acme Trading Ltd."), "acme-trading-ltd");
        assert_eq!(
            suggest_slug("  --Müller & Söhne GmbH "),
            "m-ller-s-hne-gmbh"
        );
        assert_eq!(suggest_slug("!!!"), "");
        let long = suggest_slug(&"word ".repeat(30));
        assert!(long.len() <= 40 && !long.ends_with('-'));
    }

    #[test]
    fn hosts_and_domains() {
        assert_eq!(
            normalise_host("Acme.Localhost:5173").as_deref(),
            Some("acme.localhost")
        );
        assert_eq!(normalise_host("evil host"), None);
        assert_eq!(
            slug_of_host("acme.example.com", "example.com").as_deref(),
            Some("acme")
        );
        assert_eq!(slug_of_host("a.b.example.com", "example.com"), None);
        assert_eq!(slug_of_host("example.com", "example.com"), None);
        assert_eq!(slug_of_host("notexample.com", "example.com"), None);
        assert_eq!(
            validate_domain("ERP.Acme.com", Some("atlas.io")).unwrap(),
            "erp.acme.com"
        );
        for bad in [
            "localhost",
            "10.0.0.1",
            "acme",
            "x.atlas.io",
            "atlas.io",
            "https://erp.acme.com",
            "erp.acme.com:8443",
        ] {
            assert!(
                validate_domain(bad, Some("atlas.io")).is_err(),
                "{bad} should be refused"
            );
        }
    }

    #[test]
    fn txt_answers_are_read() {
        let body = serde_json::json!({ "Answer": [
            { "type": 5, "data": "other." }, { "type": 16, "data": "\"abc123\"" }, { "type": 16, "data": "\"ab\" \"c\"" }] });
        assert_eq!(
            txt_values(&body),
            vec!["abc123".to_string(), "abc".to_string()]
        );
        assert!(txt_values(&serde_json::json!({ "Status": 3 })).is_empty());
    }
}
