//! `atlas-api audit ...`: verify and export the ledger hash chains (ADR 0055, docs/operations/audit-chain.md).
//! Needs only `DATABASE_URL`, and a role that sees every tenant (the owner role, like `migrate`). Reads only; the one
//! exception is `audit backfill`, which starts chains and chains existing rows.
use atlas_audit::chain;
use serde_json::json;
use uuid::Uuid;

const USAGE: &str = "usage: atlas-api audit verify-chain [--tenant <id|slug>] [--company <id>] [--json] | head [--tenant <id|slug>] [--json] [--sign] | backfill [--tenant <id|slug>]";

fn flag<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>, String> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(i) => args
            .get(i + 1)
            .map(|v| Some(v.as_str()))
            .ok_or_else(|| format!("{name} needs a value")),
    }
}

async fn tenants(
    pool: &sqlx::PgPool,
    which: Option<&str>,
) -> Result<Vec<Uuid>, Box<dyn std::error::Error>> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM tenants WHERE $1::text IS NULL OR id::text = $1 OR slug = $1 ORDER BY created_at, id",
    )
    .bind(which)
    .fetch_all(pool)
    .await?;
    if ids.is_empty() {
        return Err(format!("no such tenant {:?}", which.unwrap_or("")).into());
    }
    Ok(ids)
}

pub async fn run(url: &str, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    run_on(&atlas_database::open(url).await?, args).await
}

async fn run_on(pool: &sqlx::PgPool, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let which = flag(args, "--tenant")?;
    let json_out = args.iter().any(|a| a == "--json");
    match args.first().map(String::as_str) {
        Some("verify-chain") => {
            let only = flag(args, "--company")?
                .map(|c| c.parse::<Uuid>().map(|c| format!("journal:{c}")))
                .transpose()
                .map_err(|_| "--company must be a company id")?;
            let mut reports = Vec::new();
            for t in tenants(pool, which).await? {
                let mut c = pool.acquire().await?;
                for ch in chain::chains(&mut c, t).await? {
                    if only.as_ref().is_some_and(|o| *o != ch) {
                        continue;
                    }
                    // A fresh transaction per chain: READ ONLY, one snapshot, nothing is written.
                    let mut tx = pool.begin().await?;
                    let r = chain::verify(&mut tx, t, &ch, false).await?;
                    tx.rollback().await?;
                    if !json_out {
                        match (&r.first_break, r.started) {
                            (Some(b), _) => println!(
                                "BREAK tenant {t} {ch}: {} (seq {}, entry {}; expected {}, stored {}) after {} good row(s)",
                                b.reason,
                                b.seq.map_or("-".into(), |s| s.to_string()),
                                b.entry_id.as_deref().unwrap_or("-"),
                                b.expected.as_deref().unwrap_or("-"),
                                b.stored.as_deref().unwrap_or("-"),
                                r.rows_checked
                            ),
                            (None, false) => println!("not started tenant {t} {ch}: nothing chained yet (run `audit backfill`)"),
                            (None, true) => println!(
                                "ok tenant {t} {ch}: {} row(s), head seq {} hash {}",
                                r.rows_checked,
                                r.last_seq,
                                r.head_hash.as_deref().unwrap_or("-")
                            ),
                        }
                    }
                    reports.push(r);
                }
            }
            let bad = reports.iter().filter(|r| !r.ok).count();
            if json_out {
                println!("{}", json!({ "ok": bad == 0, "chains": reports }));
            } else {
                println!("{} chain(s) checked, {bad} broken", reports.len());
            }
            if bad > 0 {
                return Err("the ledger chain does not verify".into());
            }
            Ok(())
        }
        Some("head") => {
            let mut c = pool.acquire().await?;
            let mut heads = Vec::new();
            for t in tenants(pool, which).await? {
                heads.extend(chain::heads(&mut c, Some(t)).await?);
            }
            let signed = if args.iter().any(|a| a == "--sign") {
                Some(sign(&heads)?)
            } else {
                None
            };
            if json_out {
                println!("{}", json!({ "heads": heads, "signed": signed }));
            } else {
                for h in &heads {
                    println!(
                        "tenant {} {} seq {} hash {} at {}",
                        h.tenant_id, h.chain, h.last_seq, h.last_hash, h.updated_at
                    );
                }
                if let Some(s) = signed {
                    println!("signed head (RS256):\n{s}");
                }
            }
            Ok(())
        }
        Some("backfill") => {
            for t in tenants(pool, which).await? {
                let mut tx = pool.begin().await?;
                let n = chain::backfill(&mut tx, t).await?;
                tx.commit().await?;
                println!("tenant {t}: {n} row(s) chained");
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// An RS256 JWT over the heads, signed with the instance key and the audience `atlas-ledger-head`, so it can never pass
/// as an access token. The auditor checks it against `/.well-known/jwks.json` or a saved copy of the public key.
fn sign(heads: &[chain::Head]) -> Result<String, Box<dyn std::error::Error>> {
    sign_with(heads, &crate::signing_pem()?)
}

fn sign_with(heads: &[chain::Head], pem: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let iss = std::env::var("ATLAS_PUBLIC_URL").unwrap_or_else(|_| "atlas".into());
    let signer = atlas_identity::native::Signer::from_pem(pem, &iss)?;
    let iat = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    Ok(signer.sign_claims(&json!({
        "iss": signer.issuer(), "aud": "atlas-ledger-head", "typ": "atlas.ledger.head.v1", "iat": iat, "heads": heads,
    }))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn audit_rows(pool: &sqlx::PgPool) -> Uuid {
        let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('T') RETURNING id")
            .fetch_one(pool)
            .await
            .unwrap();
        for i in 0..3 {
            sqlx::query("INSERT INTO audit_logs (tenant_id, action, entity_type, entity_id) VALUES ($1, $2, 'x', gen_random_uuid())")
                .bind(t)
                .bind(format!("a.{i}"))
                .execute(pool)
                .await
                .unwrap();
        }
        t
    }

    fn a(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[sqlx::test(migrations = "../../database/migrations")]
    async fn verify_chain_exits_ok_then_fails_after_tampering(pool: sqlx::PgPool) {
        let t = audit_rows(&pool).await;
        let t = t.to_string();
        run_on(&pool, &a(&["verify-chain", "--tenant", &t, "--json"]))
            .await
            .unwrap();
        run_on(&pool, &a(&["head", "--tenant", &t])).await.unwrap();
        sqlx::query("ALTER TABLE audit_logs DISABLE TRIGGER audit_logs_no_change")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE audit_logs SET action = 'edited' WHERE seq = 2")
            .execute(&pool)
            .await
            .unwrap();
        let err = run_on(&pool, &a(&["verify-chain", "--tenant", &t]))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("does not verify"));
        assert!(run_on(&pool, &a(&["verify-chain", "--tenant", "nope"]))
            .await
            .is_err());
    }

    #[test]
    fn a_signed_head_is_a_three_part_rs256_token_with_its_own_audience() {
        let pem = include_str!("../../../crates/platform/identity/src/native/test_key.pem");
        let t = sign_with(&[], pem.as_bytes()).unwrap();
        let parts: Vec<&str> = t.split('.').collect();
        assert_eq!(parts.len(), 3);
        let payload = String::from_utf8(
            // base64url without padding; decoded by hand to avoid a new dependency
            b64(parts[1]),
        )
        .unwrap();
        assert!(
            payload.contains("\"aud\":\"atlas-ledger-head\""),
            "{payload}"
        );
    }

    fn b64(s: &str) -> Vec<u8> {
        let v = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            _ => 63,
        };
        let (mut out, mut buf, mut bits) = (Vec::new(), 0u32, 0);
        for c in s.bytes() {
            buf = buf << 6 | v(c) as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
                buf &= (1 << bits) - 1;
            }
        }
        out
    }
}
