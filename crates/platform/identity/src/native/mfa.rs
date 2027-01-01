//! TOTP second factor (ADR 0047): RFC 6238 codes, enrolment, recovery codes and the check sign-in and disable share.
//! The secret is sealed with `Vault` and never returned after enrolment; recovery codes are stored only as SHA-256.
use super::*;
use atlas_ai::Vault;
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};

const STEP_SECS: i64 = 30;
const SECRET_BYTES: usize = 20;
const RECOVERY_CODES: usize = 10;
const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// RFC 4226 dynamic truncation of HMAC-SHA1 over the step counter, 6 digits.
pub(super) fn hotp(secret: &[u8], step: u64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let h = tag.as_ref();
    let o = (h[19] & 0xf) as usize;
    let n = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]);
    format!("{:06}", n % 1_000_000)
}

/// The step `code` is valid for within one step either side of `now_step`, if any. Compared in constant time.
fn matching_step(secret: &[u8], code: &str, now_step: u64) -> Option<u64> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    (now_step.saturating_sub(1)..=now_step + 1)
        .find(|s| same(hotp(secret, *s).as_bytes(), code.as_bytes()))
}

/// Equal-length byte comparison that does not stop at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn b32_encode(b: &[u8]) -> String {
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0u32);
    for x in b {
        buf = (buf << 8) | *x as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

pub(super) fn b32_decode(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in s.bytes() {
        buf = (buf << 5) | B32.iter().position(|x| *x == c)? as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

fn random(n: usize) -> Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| NativeError::Internal("no random source".into()))?;
    Ok(b)
}

pub(super) fn now_step() -> u64 {
    (Utc::now().timestamp() / STEP_SECS).max(0) as u64
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn vault_err(e: atlas_ai::VaultError) -> NativeError {
    NativeError::Unavailable(e.0.into())
}

/// What the enrolling person needs once: the secret to type and the link a QR code carries.
pub struct Enrolment {
    pub secret: String,
    pub otpauth_uri: String,
}

pub struct MfaStatus {
    pub enabled: bool,
    pub recovery_codes_left: i64,
}

pub async fn status(pool: &PgPool, tenant: Uuid, user: Uuid) -> Result<MfaStatus> {
    let mut tx = begin_tenant(pool, tenant).await?;
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM user_mfa WHERE user_id = $1")
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?;
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_mfa_recovery WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    Ok(MfaStatus {
        enabled: enabled == Some(true),
        recovery_codes_left: if enabled == Some(true) { left } else { 0 },
    })
}

/// Stores a pending secret (replacing an earlier unconfirmed one). Conflict when MFA is already on.
pub async fn enrol(
    pool: &PgPool,
    vault: &Vault,
    tenant: Uuid,
    user: Uuid,
    rid: Option<&str>,
) -> Result<Enrolment> {
    let secret = b32_encode(&random(SECRET_BYTES)?);
    let sealed = vault.seal(tenant, &secret).map_err(vault_err)?;
    let mut tx = begin_tenant(pool, tenant).await?;
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
    let n = sqlx::query(concat!(
        "INSERT INTO user_mfa (tenant_id, user_id, secret_sealed) VALUES (", tenant!(), ", $1, $2)
         ON CONFLICT (user_id) DO UPDATE SET secret_sealed = EXCLUDED.secret_sealed, last_step = 0, created_at = now()
         WHERE user_mfa.enabled = false"
    ))
    .bind(user)
    .bind(&sealed)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(NativeError::Conflict(
            "two-step verification is already on; turn it off first".into(),
        ));
    }
    audit(
        &mut tx,
        user,
        "auth.mfa_enrol_started",
        rid,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    let label = format!("Atlas:{}", pct(&email.unwrap_or_default()));
    Ok(Enrolment {
        otpauth_uri: format!(
            "otpauth://totp/{label}?secret={secret}&issuer=Atlas&algorithm=SHA1&digits=6&period=30"
        ),
        secret,
    })
}

/// Checks `code` (a current TOTP code or an unused recovery code) for a user with MFA and spends it. False when it is wrong,
/// already used or MFA is not set up; the caller counts the failure. Must run in a tenant transaction.
/// `pending` selects the not-yet-confirmed secret (confirmation) instead of an enabled one.
async fn spend(
    c: &mut PgConnection,
    vault: Option<&Vault>,
    tenant: Uuid,
    user: Uuid,
    code: &str,
    pending: bool,
    at_step: u64,
) -> Result<Option<&'static str>> {
    let row: Option<String> = sqlx::query_scalar(
        "SELECT secret_sealed FROM user_mfa WHERE user_id = $1 AND enabled = $2 FOR UPDATE",
    )
    .bind(user)
    .bind(!pending)
    .fetch_optional(&mut *c)
    .await?;
    let Some(sealed) = row else { return Ok(None) };
    let code: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_lowercase();
    if code.len() == 6 {
        // The key is needed only here: a recovery code is checked by hash and works without it.
        let vault = vault.ok_or_else(|| {
            NativeError::Unavailable(
                "the server has no ATLAS_SECRETS_KEY, so a verification code cannot be checked; use a recovery code".into(),
            )
        })?;
        let secret = b32_decode(&vault.open(tenant, &sealed).map_err(vault_err)?)
            .ok_or_else(|| NativeError::Internal("stored secret is not base32".into()))?;
        let Some(step) = matching_step(&secret, &code, at_step) else {
            return Ok(None);
        };
        // The guard is the replay defence: only a step after the last accepted one passes, and two requests cannot both win.
        let n =
            sqlx::query("UPDATE user_mfa SET last_step = $2 WHERE user_id = $1 AND last_step < $2")
                .bind(user)
                .bind(step as i64)
                .execute(&mut *c)
                .await?
                .rows_affected();
        return Ok((n == 1).then_some("totp"));
    }
    if pending || code.len() != 16 {
        return Ok(None);
    }
    let n = sqlx::query(concat!(
        "UPDATE user_mfa_recovery SET used_at = now() WHERE user_id = $1 AND used_at IS NULL AND code_hash = ",
        hash!("$2")
    ))
    .bind(user)
    .bind(&code)
    .execute(c)
    .await?
    .rows_affected();
    Ok((n == 1).then_some("recovery"))
}

/// The sign-in check: `Ok(None)` when the user has no MFA, `Ok(Some(how))` when the code passed, an error otherwise.
pub(super) async fn check_login(
    c: &mut PgConnection,
    vault: Option<&Vault>,
    tenant: Uuid,
    user: Uuid,
    code: Option<&str>,
) -> Result<Option<&'static str>> {
    let on: Option<bool> = sqlx::query_scalar("SELECT enabled FROM user_mfa WHERE user_id = $1")
        .bind(user)
        .fetch_optional(&mut *c)
        .await?;
    if on != Some(true) {
        return Ok(None);
    }
    let Some(code) = code.filter(|c| !c.trim().is_empty()) else {
        return Err(NativeError::MfaRequired);
    };
    match spend(c, vault, tenant, user, code, false, now_step()).await? {
        Some(how) => Ok(Some(how)),
        None => Err(NativeError::InvalidCredentials),
    }
}

/// Runs the rest of a guarded attempt under row-level security, as the request's organisation.
async fn as_tenant(c: &mut PgConnection, tenant: Uuid) -> Result<()> {
    sqlx::query("SET LOCAL ROLE atlas_app")
        .execute(&mut *c)
        .await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(c)
        .await?;
    Ok(())
}

/// The failure budget an attempt counts under: the same subject as password sign-in (the account's email), so sign-in, confirm
/// and disable share the 5 failures per window. An account without an email falls back to its own subject.
async fn subject(pool: &PgPool, user: Uuid) -> Result<String> {
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(pool)
        .await?;
    Ok(email
        .map(|e| super::norm(&e))
        .unwrap_or_else(|| format!("mfa:{user}")))
}

/// Turns MFA on with a first valid code. Returns the 10 recovery codes, once. Ends the user's other sessions (all but `keep_session`):
/// refresh never asks for a code, so a session opened before enrolment would otherwise skip the second factor.
pub async fn confirm(
    pool: &PgPool,
    vault: &Vault,
    tenant: Uuid,
    user: Uuid,
    code: &str,
    keep_session: Option<Uuid>,
    ctx: &ClientCtx<'_>,
) -> Result<Vec<String>> {
    confirm_at(
        pool,
        vault,
        tenant,
        user,
        code,
        keep_session,
        ctx,
        now_step(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn confirm_at(
    pool: &PgPool,
    vault: &Vault,
    tenant: Uuid,
    user: Uuid,
    code: &str,
    keep_session: Option<Uuid>,
    ctx: &ClientCtx<'_>,
    at_step: u64,
) -> Result<Vec<String>> {
    let who = subject(pool, user).await?;
    let mut tx = guarded(pool, user, &who, ctx).await?;
    as_tenant(&mut tx, tenant).await?;
    if spend(&mut tx, Some(vault), tenant, user, code, true, at_step)
        .await?
        .is_none()
    {
        sqlx::query("RESET ROLE").execute(&mut *tx).await?;
        return Err(reject(tx, &who, ctx.ip).await?);
    }
    sqlx::query("UPDATE user_mfa SET enabled = true, confirmed_at = now() WHERE user_id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    let mut codes = Vec::with_capacity(RECOVERY_CODES);
    for _ in 0..RECOVERY_CODES {
        let h: String = random(8)?.iter().map(|b| format!("{b:02x}")).collect();
        sqlx::query(concat!(
            "INSERT INTO user_mfa_recovery (tenant_id, user_id, code_hash) VALUES (",
            tenant!(),
            ", $1, ",
            hash!("$2"),
            ")"
        ))
        .bind(user)
        .bind(&h)
        .execute(&mut *tx)
        .await?;
        codes.push(format!(
            "{}-{}-{}-{}",
            &h[0..4],
            &h[4..8],
            &h[8..12],
            &h[12..16]
        ));
    }
    let ended = super::revoke_sessions(&mut tx, user, keep_session, "logout_all").await?;
    audit(
        &mut tx,
        user,
        "auth.mfa_enabled",
        ctx.request_id,
        serde_json::json!({ "other_sessions_ended": ended }),
    )
    .await?;
    sqlx::query("RESET ROLE").execute(&mut *tx).await?;
    limit_record(&mut *tx, "login", &who, ctx.ip, true).await;
    tx.commit().await?;
    Ok(codes)
}

/// Turns MFA off. Needs a current code or a recovery code.
pub async fn disable(
    pool: &PgPool,
    vault: &Vault,
    tenant: Uuid,
    user: Uuid,
    code: &str,
    ctx: &ClientCtx<'_>,
) -> Result<()> {
    let who = subject(pool, user).await?;
    let mut tx = guarded(pool, user, &who, ctx).await?;
    as_tenant(&mut tx, tenant).await?;
    if spend(&mut tx, Some(vault), tenant, user, code, false, now_step())
        .await?
        .is_none()
    {
        sqlx::query("RESET ROLE").execute(&mut *tx).await?;
        return Err(reject(tx, &who, ctx.ip).await?);
    }
    for sql in [
        "DELETE FROM user_mfa_recovery WHERE user_id = $1",
        "DELETE FROM user_mfa WHERE user_id = $1",
    ] {
        sqlx::query(sql).bind(user).execute(&mut *tx).await?;
    }
    audit(
        &mut tx,
        user,
        "auth.mfa_disabled",
        ctx.request_id,
        serde_json::json!({}),
    )
    .await?;
    sqlx::query("RESET ROLE").execute(&mut *tx).await?;
    limit_record(&mut *tx, "login", &who, ctx.ip, true).await;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_6238_sha1_vectors() {
        let secret = b"12345678901234567890";
        for (t, want) in [
            (59u64, "287082"),
            (1111111109, "081804"),
            (1111111111, "050471"),
            (1234567890, "005924"),
            (2000000000, "279037"),
        ] {
            assert_eq!(hotp(secret, t / 30), want, "t={t}");
        }
    }

    #[test]
    fn window_is_one_step_either_side_and_rejects_junk() {
        let s = b"12345678901234567890";
        let c = hotp(s, 100);
        assert_eq!(matching_step(s, &c, 100), Some(100));
        assert_eq!(matching_step(s, &c, 101), Some(100));
        assert_eq!(matching_step(s, &c, 99), Some(100));
        assert_eq!(matching_step(s, &c, 102), None);
        for bad in ["", "12345", "1234567", "12345a", "１２３４５６"] {
            assert_eq!(matching_step(s, bad, 100), None);
        }
    }

    #[test]
    fn base32_matches_rfc_4648_and_round_trips() {
        assert_eq!(b32_encode(b"foobar"), "MZXW6YTBOI");
        assert_eq!(
            b32_encode(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
        assert_eq!(b32_decode("MZXW6YTBOI").unwrap(), b"foobar");
        assert_eq!(
            b32_decode(&b32_encode(&[0xff, 1, 2, 3, 4])).unwrap(),
            [0xff, 1, 2, 3, 4]
        );
        assert!(b32_decode("mzxw").is_none());
    }
}
