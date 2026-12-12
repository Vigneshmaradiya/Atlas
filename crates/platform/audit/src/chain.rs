//! Reading and verifying the hash chains (ADR 0055). The chains are written by database triggers; this module only reads.
//! Verification rebuilds the canonical bytes from raw column values and hashes them here, never by calling a database function.
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

const PAGE: i64 = 500;
// Same format as `ledger_ts` in migration 0056, written inline so verification does not depend on a replaceable function.
const TS: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'";

/// One field of the canonical form: `<utf-8 byte length>:<value>`, `-` for NULL.
fn enc(v: Option<&str>) -> String {
    v.map_or("-".into(), |v| format!("{}:{v}", v.len()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `SHA-256` of the canonical text, as lower-case hex.
fn digest(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

/// The hash a chain starts from (`ledger_genesis` in the migration).
pub fn genesis(tenant: Uuid, chain: &str) -> String {
    let t = tenant.to_string();
    digest(
        &[
            enc(Some("atlas.ledger.v1")),
            enc(Some("genesis")),
            enc(Some(&t)),
            enc(Some(chain)),
        ]
        .concat(),
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct Head {
    pub tenant_id: Uuid,
    pub chain: String,
    pub last_seq: i64,
    pub last_hash: String,
    pub chain_started_at: String,
    pub updated_at: String,
}

/// Current heads, of one tenant or of all. Needs a role that sees them (the owner role in the CLI, `atlas_app` with a tenant set).
pub async fn heads(c: &mut PgConnection, tenant: Option<Uuid>) -> Result<Vec<Head>, sqlx::Error> {
    let rows: Vec<(Uuid, String, i64, String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT tenant_id, chain, last_seq, encode(last_hash, 'hex'), to_char(chain_started_at AT TIME ZONE 'UTC', {TS}),
                to_char(updated_at AT TIME ZONE 'UTC', {TS})
           FROM ledger_chain_heads WHERE ($1::uuid IS NULL OR tenant_id = $1) ORDER BY tenant_id, chain"
    )))
    .bind(tenant)
    .fetch_all(c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Head {
            tenant_id: r.0,
            chain: r.1,
            last_seq: r.2,
            last_hash: r.3,
            chain_started_at: r.4,
            updated_at: r.5,
        })
        .collect())
}

/// Starts the tenant's chains and chains existing rows (idempotent). Returns how many rows it chained.
pub async fn backfill(c: &mut PgConnection, tenant: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT ledger_chain_backfill($1)")
        .bind(tenant)
        .fetch_one(c)
        .await
}

#[derive(Debug, Clone, Serialize)]
pub struct Break {
    pub seq: Option<i64>,
    pub entry_id: Option<String>,
    pub reason: String,
    pub expected: Option<String>,
    pub stored: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub tenant_id: Uuid,
    pub chain: String,
    /// False when no head exists yet: nothing has been chained, only the append-only triggers cover this data.
    pub started: bool,
    pub rows_checked: i64,
    pub last_seq: i64,
    pub head_hash: Option<String>,
    pub ok: bool,
    pub first_break: Option<Break>,
}

struct Item {
    seq: Option<i64>,
    id: String,
    head_part: String,
    tail_part: String,
    prev: Option<String>,
    hash: Option<String>,
}

type JournalRow = (
    Option<i64>,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

async fn journal_page(
    c: &mut PgConnection,
    tenant: Uuid,
    company: Uuid,
    after: i64,
) -> Result<Vec<Item>, sqlx::Error> {
    let rows: Vec<JournalRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT seq, id::text, company_id::text, number, to_char(entry_date, 'YYYY-MM-DD'), currency, seq::text AS seq_txt, memo,
                reverses_id::text, to_char(posted_at AT TIME ZONE 'UTC', {TS}), posted_by::text,
                encode(prev_hash, 'hex'), encode(entry_hash, 'hex')
           FROM journal_entries WHERE tenant_id = $1 AND company_id = $2 AND seq > $3 ORDER BY seq LIMIT {PAGE}"
    )))
    .bind(tenant)
    .bind(company)
    .bind(after)
    .fetch_all(&mut *c)
    .await?;
    let ids: Vec<Uuid> = rows.iter().filter_map(|r| r.1.parse().ok()).collect();
    let lines: Vec<LineRow> =
        sqlx::query_as(
            "SELECT l.entry_id::text, l.line_no::text, l.account_id::text, l.debit::text, l.credit::text, l.cost_centre_id::text, l.description
               FROM journal_lines l WHERE l.tenant_id = $1 AND l.entry_id = ANY($2) ORDER BY l.entry_id, l.line_no",
        )
        .bind(tenant)
        .bind(&ids)
        .fetch_all(&mut *c)
        .await?;
    let t = tenant.to_string();
    Ok(rows
        .into_iter()
        .map(|r| {
            let mine: Vec<_> = lines.iter().filter(|l| l.0 == r.1).collect();
            let body: String = mine
                .iter()
                .map(|l| {
                    [
                        enc(Some(&l.1)),
                        enc(Some(&l.2)),
                        enc(Some(&l.3)),
                        enc(Some(&l.4)),
                        enc(l.5.as_deref()),
                        enc(l.6.as_deref()),
                    ]
                    .concat()
                })
                .collect();
            Item {
                seq: r.0,
                head_part: [
                    enc(Some("atlas.ledger.v1")),
                    enc(Some("journal")),
                    enc(Some(&t)),
                    enc(Some(&r.2)),
                    enc(Some(&r.1)),
                    enc(Some(&r.3)),
                    enc(Some(&r.4)),
                    enc(Some(&r.5)),
                    enc(r.7.as_deref()),
                    enc(r.8.as_deref()),
                    enc(Some(&r.6)),
                    enc(r.9.as_deref()),
                    enc(r.10.as_deref()),
                ]
                .concat(),
                tail_part: enc(Some(&mine.len().to_string())) + &body,
                id: r.1,
                prev: r.11,
                hash: r.12,
            }
        })
        .collect())
}

type LineRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

type AuditRow = (
    Option<i64>,
    String,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

async fn audit_page(
    c: &mut PgConnection,
    tenant: Uuid,
    after: i64,
) -> Result<Vec<Item>, sqlx::Error> {
    let rows: Vec<AuditRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT seq, id::text, actor_user_id::text, action, entity_type, entity_id::text, request_id, metadata::text,
                to_char(created_at AT TIME ZONE 'UTC', {TS}), actor_kind, encode(prev_hash, 'hex'), encode(entry_hash, 'hex')
           FROM audit_logs WHERE tenant_id = $1 AND seq > $2 ORDER BY seq LIMIT {PAGE}"
    )))
    .bind(tenant)
    .bind(after)
    .fetch_all(c)
    .await?;
    let t = tenant.to_string();
    Ok(rows
        .into_iter()
        .map(|r| Item {
            seq: r.0,
            head_part: [
                enc(Some("atlas.ledger.v1")),
                enc(Some("audit")),
                enc(Some(&t)),
                enc(Some(&r.1)),
                enc(r.0.map(|s| s.to_string()).as_deref()),
                enc(r.2.as_deref()),
                enc(Some(&r.3)),
                enc(Some(&r.4)),
                enc(r.5.as_deref()),
                enc(r.6.as_deref()),
                enc(Some(&r.7)),
                enc(Some(&r.8)),
                enc(Some(&r.9)),
            ]
            .concat(),
            tail_part: String::new(),
            id: r.1,
            prev: r.10,
            hash: r.11,
        })
        .collect())
}

fn broken(
    seq: i64,
    id: &str,
    reason: &str,
    expected: Option<String>,
    stored: Option<String>,
) -> Break {
    Break {
        seq: Some(seq),
        entry_id: Some(id.into()),
        reason: reason.into(),
        expected,
        stored,
    }
}

/// Recomputes one chain from the stored data, in `seq` order, in constant memory. `c` must be a connection in a fresh
/// transaction: this sets it `REPEATABLE READ, READ ONLY` (one snapshot for the whole scan) and writes nothing. With
/// `as_app` it also drops to `atlas_app` for the tenant, so row security applies (the API); the CLI uses the owner role.
pub async fn verify(
    c: &mut PgConnection,
    tenant: Uuid,
    chain: &str,
    as_app: bool,
) -> Result<Report, sqlx::Error> {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *c)
        .await?;
    if as_app {
        sqlx::query("SET LOCAL ROLE atlas_app")
            .execute(&mut *c)
            .await?;
    }
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *c)
        .await?;
    let head: Option<(i64, String)> = sqlx::query_as(
        "SELECT last_seq, encode(last_hash, 'hex') FROM ledger_chain_heads WHERE tenant_id = $1 AND chain = $2",
    )
    .bind(tenant)
    .bind(chain)
    .fetch_optional(&mut *c)
    .await?;
    let company: Option<Uuid> = chain.strip_prefix("journal:").and_then(|s| s.parse().ok());
    let mut r = Report {
        tenant_id: tenant,
        chain: chain.into(),
        started: head.is_some(),
        rows_checked: 0,
        last_seq: 0,
        head_hash: head.as_ref().map(|h| h.1.clone()),
        ok: true,
        first_break: None,
    };
    let Some((head_seq, head_hash)) = head else {
        // No head, yet rows carry a chain: the head row was deleted.
        let chained: i64 = match chain.strip_prefix("journal:").and_then(|s| s.parse::<Uuid>().ok()) {
            Some(co) => sqlx::query_scalar(
                "SELECT count(*) FROM journal_entries WHERE tenant_id = $1 AND company_id = $2 AND seq IS NOT NULL",
            )
            .bind(tenant)
            .bind(co)
            .fetch_one(&mut *c)
            .await?,
            None => sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE tenant_id = $1 AND seq IS NOT NULL")
                .bind(tenant)
                .fetch_one(&mut *c)
                .await?,
        };
        if chained > 0 {
            r.ok = false;
            r.first_break = Some(Break {
                seq: None,
                entry_id: None,
                reason: format!("the chain head is missing but {chained} row(s) are chained"),
                expected: None,
                stored: None,
            });
        }
        return Ok(r);
    };
    let mut prev = genesis(tenant, chain);
    'scan: loop {
        let page = match company {
            Some(co) => journal_page(c, tenant, co, r.last_seq).await?,
            None => audit_page(c, tenant, r.last_seq).await?,
        };
        if page.is_empty() {
            break;
        }
        for it in page {
            let seq = it.seq.unwrap_or(0);
            if seq != r.last_seq + 1 {
                r.first_break = Some(broken(
                    seq,
                    &it.id,
                    "gap in seq: a row is missing",
                    Some((r.last_seq + 1).to_string()),
                    Some(seq.to_string()),
                ));
                break 'scan;
            }
            if it.prev.as_deref() != Some(&prev) {
                r.first_break = Some(broken(
                    seq,
                    &it.id,
                    "prev_hash does not match the previous row",
                    Some(prev.clone()),
                    it.prev,
                ));
                break 'scan;
            }
            let calc = digest(&(it.head_part.clone() + &enc(Some(&prev)) + &it.tail_part));
            if it.hash.as_deref() != Some(&calc) {
                r.first_break = Some(broken(
                    seq,
                    &it.id,
                    "entry_hash does not match the stored data",
                    Some(calc),
                    it.hash,
                ));
                break 'scan;
            }
            prev = calc;
            r.last_seq = seq;
            r.rows_checked += 1;
        }
    }
    if r.first_break.is_none() {
        let unchained: i64 = match company {
            Some(co) => sqlx::query_scalar(
                "SELECT count(*) FROM journal_entries WHERE tenant_id = $1 AND company_id = $2 AND status = 'posted' AND seq IS NULL",
            )
            .bind(tenant)
            .bind(co)
            .fetch_one(&mut *c)
            .await?,
            None => sqlx::query_scalar(
                "SELECT count(*) FROM audit_logs WHERE tenant_id = $1 AND seq IS NULL",
            )
            .bind(tenant)
            .fetch_one(&mut *c)
            .await?,
        };
        if unchained > 0 {
            r.first_break = Some(Break {
                seq: None,
                entry_id: None,
                reason: format!(
                    "{unchained} row(s) after the chain start have no seq (a trigger was off)"
                ),
                expected: None,
                stored: None,
            });
        } else if (r.last_seq, prev.as_str()) != (head_seq, head_hash.as_str()) {
            r.first_break = Some(Break {
                seq: Some(r.last_seq),
                entry_id: None,
                reason: format!(
                    "head says seq {head_seq}: rows at the end are missing or the head was changed"
                ),
                expected: Some(head_hash),
                stored: Some(prev),
            });
        }
    }
    r.ok = r.first_break.is_none();
    Ok(r)
}

/// The chains to verify for a tenant: every head, plus the audit chain and any company with posted entries and no head yet.
pub async fn chains(c: &mut PgConnection, tenant: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT chain FROM ledger_chain_heads WHERE tenant_id = $1
         UNION SELECT 'audit'
         UNION SELECT 'journal:' || company_id::text FROM journal_entries WHERE tenant_id = $1 AND status = 'posted'
         ORDER BY 1",
    )
    .bind(tenant)
    .fetch_all(c)
    .await
}
