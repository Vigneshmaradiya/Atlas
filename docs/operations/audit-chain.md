# Audit chain: proving posted records were not altered

Design and limits: [ADR 0028](../decisions/0028-ledger-hash-chain.md). **This is a foundation slice with no compliance claim
for any country or standard, and no accountant or auditor has reviewed it.**

## What it is

Every posted journal entry (one chain per company) and every audit log row (one chain per organisation) carries `seq`
(1, 2, 3 ..., no gaps), `prev_hash` and `entry_hash`. The hash is SHA-256 over the entry's data and the previous hash, so
changing, deleting, inserting or reordering any row breaks every hash after it. The database computes it in the same
transaction as the posting (a trigger), so no code path can skip it.

## What it proves, and what it does not

- Proves: a row that is in the chain today is exactly what was written when it was chained, **provided you hold a head
  (`seq`, hash) that was exported earlier**. Any later edit, deletion or insertion before that head shows as a break.
- Does not prove: that the posting was correct or lawful; anything from before the chain started (see below); columns not in
  the hash (the period id; tables outside the two chains).
- **A database owner can rewrite a whole chain consistently** (edit, then recompute every later hash). Only a head stored
  outside the database defeats that. Without an external copy the chain detects careless or partial edits only.
- Rolling the database back to an older backup is invisible unless you compare with a later exported head.

## Operating it

Needs `DATABASE_URL` of a role that sees all organisations (the same one `atlas-api migrate` uses). All commands are read
only except `backfill`.

```
atlas-api audit head [--tenant <id|slug>] [--json] [--sign]
atlas-api audit verify-chain [--tenant <id|slug>] [--company <id>] [--json]
atlas-api audit backfill [--tenant <id|slug>]
```

- `head` prints each chain's `seq`, hash and time. `--sign` adds an RS256 JWT over the heads, signed with the instance key
  (`ATLAS_SIGNING_KEY`), audience `atlas-ledger-head`.
- `verify-chain` recomputes every hash from the stored columns, in Rust (never by a database function), page by page in
  constant memory, one read-only snapshot per chain. Exit code 0 when every chain verifies, 1 on the first break of any chain,
  with the chain, `seq`, entry id, reason and expected versus stored hash. Cost is linear: about 60 ms per 1000 rows in a
  local test.
- `backfill` starts the chains of an organisation and chains rows that already exist, in a stable order (journal: `posted_at`,
  id; audit: `created_at`, id). It is idempotent. `scripts/upgrade.sh` runs it right after the migration. If it did not run, it
  happens automatically inside the first posting or audit write of each organisation, which on a large history can exceed the
  statement timeout (that write then fails and retries the work); so on a large history run it once up front, off peak.
- In the app, **Administration > Ledger integrity** (permission `audit.read`, admin and accountant) shows each head, how many
  entries it covers and the last check, and has **Verify now** (same recomputation, linear in rows: use the command on big
  ledgers). `GET /audit/chain/status`, `POST /audit/chain/verify`.

### Export the head regularly (the part that makes it count)

One cron line on the host (monthly or daily as your auditor wants), written somewhere the database administrator cannot edit
(e-mail to the auditor, a printed page, a write-once bucket):

```
15 2 * * *  docker compose exec -T api atlas-api audit head --json --sign >> /var/log/atlas-heads.jsonl && mail -s "Atlas ledger head" auditor@example.com < /var/log/atlas-heads.jsonl
```

## How an auditor verifies

1. Take a signed head you kept: the JWT from `audit head --sign`. Its payload lists `{tenant_id, chain, last_seq, last_hash,
   updated_at}` for each chain.
2. Check the signature with the instance public key (the token has no `exp`, so turn the expiry check off or the library will reject it): `https://<atlas>/.well-known/jwks.json` (match the token header `kid`), or a
   copy of that key you saved at the time. **Keep the public key for every `kid`**: if the signing key is rotated, old heads
   can only be verified with the old public key. Any RS256 JWT tool works; the audience must be `atlas-ledger-head`.
3. Run `atlas-api audit verify-chain --tenant <id> --json` (or have the operator run it while you watch). It must exit 0.
4. Check that the chain still contains your anchored point: in the stored data, the row with that `seq` has `entry_hash` equal to
   the signed `last_hash` (`SELECT encode(entry_hash,'hex') FROM journal_entries WHERE tenant_id = .. AND company_id = .. AND
   seq = ..`, or `audit_logs`). A verified chain whose row at `seq` has a different hash than the signed head means the history
   was rewritten after the head was issued.
5. To check the hashing independently of Atlas, rebuild the canonical bytes from the columns as defined in ADR 0028 (length
   prefixed fields, lower-case hex, UTC timestamps) and SHA-256 them; the Rust code is `crates/platform/audit/src/chain.rs`.

## History before the chain start

Rows that exist when a chain starts are chained by `backfill` in a stable order, which is not their true commit order. The
chain proves they have not changed **since the backfill ran** (and since you export a head), not what they were before.
Before the start, only the existing append-only triggers cover them. The head row (`ledger_chain_heads.chain_started_at`) says when
each chain started.

## Cost

Measured on a developer laptop against local Postgres 17, unoptimised test build, one posting per transaction, 1000 postings
each, same schema with and without the chain triggers: **about 0.4 ms added per posting** (2.29 ms to 2.68 ms), which includes
the audit row hash. This is a serial figure: contention under parallel posting is not measured. Every transaction that writes an audit row locks
that organisation's audit head until commit, so audited writes of one organisation serialise from that point. Organisations do
not block each other, except where a partner action writes an audit row into the other organisation (ADR 0026). Postgres
may abort one of two transactions that lock in opposite orders (for example stock posting, which writes audit and then locks a
period, against closing that period, which locks it and then writes audit); nothing is lost and the aborted one can be retried. Re-run with
`cargo test -p atlas-finance --test chain -- --ignored --nocapture`.

## If verification fails

Do not edit anything. Note the chain, `seq` and entry id from the report, take a database backup as evidence, and compare with
the last exported head and with an older backup to find when the row changed. Corrections to posted entries are reversal
entries, never edits.
