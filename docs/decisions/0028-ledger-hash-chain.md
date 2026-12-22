# 0028: Tamper-evident ledger (SHA-256 hash chains over posted journal entries and the audit log)

Status: accepted for the foundation slice (product plan O1), by the product owner's instruction. **No compliance claim for any
country or standard.** No accountant or auditor has reviewed it.
Source: `docs/strategy/compliance-roadmap.md`, `docs/strategy/product-plan.md` (O1), ADR 0013 (finance), `0005_audit.sql`.

## Context

Posted journal entries and audit rows are already append-only: triggers refuse UPDATE and DELETE, and the app role has no such
grants. That stops the application and an honest operator from changing history by mistake. It does not let an *auditor* prove
afterwards that a posted record is exactly what was posted: anyone with owner rights can disable a trigger, edit a row and
re-enable it, leaving no trace.

## Decision

1. **Two kinds of chain, linked by hashes.** Each posted journal entry belongs to the chain of its `(tenant, company)`. Each
   `audit_logs` row belongs to the chain of its tenant. A row stores `seq` (1, 2, 3 ... gapless within its chain), `prev_hash`
   (the previous row's `entry_hash`; the genesis hash for `seq` 1) and `entry_hash` (SHA-256 of the canonical bytes below,
   which include `prev_hash`). Changing, deleting, inserting or reordering any row breaks every later hash.
2. **Computed in the database, by trigger, in the posting transaction.** Rust could forget a code path (stock posting, imports,
   a future module); a trigger cannot be skipped by application code. The trigger fires on `journal_entries` when `status`
   goes `draft -> posted` (named `je_zchain` so it runs after `je_guard`, which validates the period) and `BEFORE INSERT` on
   `audit_logs`. Functions are `SECURITY DEFINER` with a fixed `search_path`, so the app role needs no write access to the
   chain columns or the heads table, and `atlas_app` cannot forge a head.
3. **Serialising writers.** `ledger_chain_heads (tenant_id, chain, last_seq, last_hash, genesis_hash, chain_started_at,
   updated_at)` holds one row per chain. A trigger locks its head row `FOR UPDATE`, takes `last_seq + 1`, and writes the new
   head in the same transaction. Two postings cannot fork the chain or reuse a `seq`; a rollback also rolls back the head, so
   `seq` has no gaps. Chain keys: `audit` and `journal:<company_id>`.
   - **Lock order is always audit head, then journal head.** A posting writes an audit row, and stock posting writes audit rows
     before it posts, so locking the other way round would deadlock. The journal trigger therefore takes the audit head first.
   - **Cost, stated plainly:** the audit head is a per-tenant lock held until commit, so every transaction that writes an audit
     row serialises with the others of the same tenant from that moment. Tenants do not block each other, except that a partner action (ADR 0026) writes an audit row into the counterparty's tenant and so takes that tenant's head. This lowers
     per-tenant write concurrency below the figures in `docs/operations/capacity.md`; the measured cost per posting is in
     `docs/operations/audit-chain.md` and the PR. A later design can chain in a background step, at the price of leaving the
     "same transaction" guarantee; not done now.
4. **Canonical bytes (version 1).** Every field is written as `<byte length>:<value>` (UTF-8 byte length, decimal; `-` for
   NULL), fields concatenated with no separator, so no value can imitate another field. The hashed text is the fields in this
   exact order, then SHA-256 over the UTF-8 bytes; hashes are stored as `bytea` and written as lower-case hex inside the text.
   - Journal: `atlas.ledger.v1`, `journal`, tenant id, company id, entry id, number, entry date (`YYYY-MM-DD`), currency, memo,
     reverses id, `seq`, `posted_at`, `posted_by`, `prev_hash`, number of lines, then for each line in `line_no` order:
     `line_no`, account id, debit, credit, cost centre id (the dimension), description.
   - Audit: `atlas.ledger.v1`, `audit`, tenant id, row id, `seq`, actor user id, action, entity type, entity id, request id,
     metadata, created at, actor kind, `prev_hash`.
   - Genesis hash: SHA-256 of the fields `atlas.ledger.v1`, `genesis`, tenant id, chain key.
   - Ids are lower-case hyphenated UUID text. Amounts are `numeric(18,4)::text` (always four decimals, e.g. `100.0000`).
     Timestamps are UTC with microseconds, `YYYY-MM-DDThh:mm:ss.uuuuuuZ` (a fixed `to_char`, never the session time zone).
     `metadata` is PostgreSQL's `jsonb::text` rendering (keys ordered by length then bytes, one space after `:` and `,`).
5. **Verification recomputes outside the database logic.** `atlas-api audit verify-chain` reads the raw column values as text
   and rebuilds the bytes in Rust with `sha2`; it never calls a database function, because a function the owner can replace
   would let a tamperer hide the change. A test asserts the Rust bytes equal the trigger's. It scans in keyset pages
   (`seq > last ORDER BY seq LIMIT n`, constant memory) inside a `READ ONLY REPEATABLE READ` transaction and reports the first
   break: a gap in `seq` (a deleted row), a `prev_hash` that does not match, an `entry_hash` that does not match the data, a
   row with no `seq` after the chain started (a trigger was off), or a head that disagrees with the last row (tail removed).
6. **Existing history.** The chain of a tenant (audit) or company (journal) starts when its head row is first created, at its
   first new posting or audit row, or by `atlas-api audit backfill`. Creating the head also runs `ledger_chain_backfill`:
   rows that already exist are chained first, in a deterministic order (journal: `posted_at, id`; audit: `created_at, id`), so
   live rows always follow them. It is idempotent: rows that already have a `seq` are never touched. It may be slow on large
   history (one pass, in the first transaction that triggers it); `audit backfill` lets an operator do it up front. Backfilled
   order is a stable ordering, not the true commit order. **History before the chain start is covered only by the append-only
   triggers, not by a hash chain.** A backfilled chain proves nothing about what the data was before the backfill ran; it
   proves it has not changed since an exported head.
7. **Chain columns are immutable.** `je_guard` and `audit_logs_immutable` keep refusing every change to a posted row, with one
   narrow exception used by the definer-owned backfill: `seq` goes from NULL to a value and no other column changes. The app
   role has no UPDATE grant on the chain columns. A new trigger on `journal_lines` refuses UPDATE and DELETE of lines of a
   posted entry (lines were protected by grants only until now), and a posted entry cannot be inserted directly.
8. **Anchoring.** `atlas-api audit head [--json] [--sign]` prints the current heads. `--sign` wraps them in an RS256 JWT signed
   with the instance key (`ATLAS_SIGNING_KEY`, the key that signs access tokens; a separate audience, `atlas-ledger-head`, so a
   head can never be used as an access token). Organisations print or e-mail it on a schedule (a documented cron line, no
   worker job). An auditor later checks the signature with the public key (`/.well-known/jwks.json`, or a copy they kept: key
   rotation changes the `kid`, so keep the key per `kid`) and checks that the chain, recomputed today, still contains the
   anchored `(seq, hash)`.
9. **Permission.** `audit.read` (new; admin through `*`, and the accountant role) allows `GET /audit/chain/status` and
   `POST /audit/chain/verify`. It is excluded from the `@read` wildcard, so viewers and other roles do not get it.
   Verification results are recorded in an append-only `ledger_chain_verifications` table, written after the read-only scan
   in its own transaction.

## Honest limits

- A database owner (or anyone who can change the schema and the trigger) can rewrite a whole chain consistently: recompute
  every hash after editing. **The guarantee is detection when a head is exported or anchored outside the database** and the
  chain is later shown to disagree with it. Without an external anchor the chain only detects careless or partial edits.
- It proves records are unchanged *since posting*; it does not prove the original posting was correct, complete or lawful.
- Dropping the whole database, or rolling it back to a backup older than the last anchored head, is visible only by comparing
  with the anchor.
- Hashes cover the stored columns listed above. Other columns (for example the period id) are not hashed. Tables outside the
  two chains (subledgers, stock) are not covered.
- Seq within a chain is serial per tenant (audit) or company (journal), which costs concurrency (point 3). The audit head lock also
  adds a deadlock case: one transaction writes audit and then locks a row (stock posting, then the fiscal period) while another
  locks that row and then writes audit (closing the period). Postgres aborts one; nothing is lost; it can be retried.
- The automatic backfill on the first write runs inside a user request and can exceed the statement timeout on a large history;
  `scripts/upgrade.sh` therefore runs `atlas-api audit backfill` right after the migration. The 0.4 ms per posting measured is
  serial only; contention is not measured.
- A signed head has no `exp`; verifiers that require one must have expiry validation switched off.

## Consequences

- One migration (0056): new columns (all nullable), `ledger_chain_heads`, `ledger_chain_verifications`, triggers, backfill
  function, `audit.read`.
- `sha2` is added to `atlas-audit`: it is already in the lock file (webhooks), the hash must be computed outside the database.
- Anything that rewrites `audit_logs` or posted entries (a restore into another database, a data fix) must be redone through
  reversal entries, never by editing rows.
