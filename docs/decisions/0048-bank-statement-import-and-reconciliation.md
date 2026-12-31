# 0048: Bank statement import and reconciliation

Status: proposed. Nothing is built; this record fixes the rules before the first migration. Builds on ADR 0013 (finance), 0015 (accounts payable),
0017 (accounts receivable), 0028 (ledger hash chain), 0030 (multi-currency) and 0001 (tenant isolation). No accountant has reviewed it and it makes
no compliance claim for any country or bank format.

## Context

Finance posts journals, supplier payments and customer receipts, but there is no way to compare the books with the bank. The README says so ("No bank
reconciliation"). A bookkeeper needs to load what the bank reports, tie each bank line to a posted entry, and see what is left over on either side.
The foundation already has the pieces: `finance_account_settings.bank_account_id` names a bank ledger account, posted journal entries are append-only
and corrected by reversal (ADR 0013, 0028), payments post through `payments::post_payment`, and every state change writes an audit entry.

## Decision

### Invariants (the rules every later slice must keep)

1. **Reconciliation never edits the ledger.** It reads posted journal lines and writes only its own tables. A bank line that matches nothing is
   resolved by posting a new journal entry (a bank fee, interest, a payment nobody recorded) through the existing `journal` or `payments` code, then
   matching that. A wrong match is undone by an "unmatch" row, never by changing a posted entry. A posted entry that turns out wrong is reversed as
   today (`journal::reverse`), and the reversal pair is matched like any other lines.
2. **Imported statement lines are immutable.** Once a line is stored it is never updated or deleted by the app role (same trigger and grant approach
   as `journal_entries`). A re-import of a corrected file creates a new statement; it does not overwrite.
3. **Matches are append-only.** A match is a row; unmatching adds a row that ends it (`ended_at`, `ended_by`, `end_reason` set once, never edited
   again) so the history of who tied what stays. At most one active match covers a given statement line or journal line amount (see Matching).
4. **Money is `numeric(18,4)`/`rust_decimal`, never a float.** A statement line has a signed amount in the bank account's currency. A match may not
   tie amounts in different currencies; a foreign-currency bank account is matched in its own currency, and exchange differences stay with ADR 0033.
5. **Importing is idempotent.** Loading the same file twice, or two files that overlap, must not create duplicate lines.
6. **Reconciled means provable.** A statement may be marked reconciled only if its closing balance equals the opening balance plus the sum of its
   lines, and every line is matched or explicitly marked "no entry needed" with a reason, and the matched journal lines net to the same total.
   Otherwise the difference is shown, not hidden.

### Data model sketch (names indicative; the migration slice decides final columns)

All tables carry `tenant_id` with a composite `(tenant_id, id)` unique key, composite foreign keys, and row level security as in ADR 0001.

- `bank_accounts (id, tenant_id, company_id, ledger_account_id, name, iban_or_number, currency, active)`: links a real bank account to a ledger
  account of the same company and currency. One ledger account maps to at most one bank account.
- `bank_statements (id, tenant_id, company_id, bank_account_id, source_format, file_sha256, period_from, period_to, opening_balance,
  closing_balance, status draft|imported|reconciled, imported_by, imported_at, reconciled_by, reconciled_at)`. `file_sha256` is unique per bank
  account: the same file twice is refused with a clear message.
- `bank_statement_lines (id, tenant_id, statement_id, line_no, booking_date, value_date, amount, currency, counterparty, reference, bank_ref,
  dedupe_key)`. `dedupe_key` is a hash of bank account, booking date, amount, bank reference and (when the bank gives none) a sequence number within
  that day; unique per bank account, so overlapping files do not double-load a line.
- `bank_matches (id, tenant_id, statement_line_id, journal_line_id, amount, kind auto|manual, rule, confidence, created_by, created_at,
  ended_at, ended_by, end_reason)`. One statement line may match several journal lines (a batch deposit) and one journal line several statement
  lines (a part payment); the sum of active match amounts on either side may not exceed that side's amount. This is enforced by a constraint trigger,
  not only by Rust.
- `bank_line_dispositions (statement_line_id, kind no_entry_needed|posted_entry, reason, journal_entry_id)` for lines settled without a match.

### Matching rules

Suggestions are computed in Rust and returned for a person to accept; nothing matches silently in the first version.

1. Candidates are posted journal lines on the bank's ledger account, same company and currency, not yet fully matched.
2. Exact reference: the statement reference contains a payment or receipt number (for example `SP-000123`) and the amount is equal. Highest
   confidence.
3. Amount and date: equal amount, journal date within a small window (default 5 days, a per-company setting), a single candidate. Medium confidence.
4. Several candidates with the same amount are all listed and none is chosen. A sum match (one bank line against several payments) is offered only
   when the combination is unique within the window; the search is bounded to a small number of candidates so it cannot run away.
5. Direction must agree: money out of the bank is a credit on the bank ledger account; the signs are checked, never assumed.
6. Every suggestion records the rule that produced it, so a reviewer can see why. An auto-accept option for the exact-reference rule is left as an
   open question and is not part of the first slices.

### Permissions and audit

- New permissions: `bank.read` (see statements and matches), `bank.import` (upload a statement), `bank.reconcile` (match, unmatch, mark reconciled).
  The tenant administrator role gets all three; finance roles get them as the role editor assigns (ADR 0005 scope applies per company).
- Marking a statement reconciled needs a different user from the one who imported it, in the style of the existing `posted_by <> created_by` checks on
  payments; whether to require this by default is an open question.
- Each state change writes an `atlas_audit::record` entry in the same transaction: `bank_statement.imported`, `bank_match.created`,
  `bank_match.ended`, `bank_statement.reconciled`, `bank_account.created`. Entries carry the ids, never the raw statement text. These audit rows join
  the tamper-evident audit chain of ADR 0028 for free. Reconciliation rows themselves are not hashed into the journal chain.
- Statement files contain personal and financial data. They are stored as parsed lines, not as the original upload, unless a later slice adds
  attachment storage with its own retention rule (ADR 0002).

### Tenant isolation

Every access goes through `atlas_database::begin_tenant`; each new table has RLS and composite `(tenant_id, id)` foreign keys, so a line in one
organisation can never point at a journal line of another. Isolation tests follow the existing pattern (a second tenant sees and matches nothing).
The upload is size-limited and parsed with a hard cap on lines; a malformed row fails the whole import and writes nothing (one transaction).

## Slices for later pull requests

1. Migration and bank accounts: `bank_accounts` table, create/list, `bank.*` permissions, audit, RLS tests.
2. Import: CSV with a documented column mapping (no bank-specific formats yet), dedupe, opening/closing balance check, statement list and detail.
3. Manual matching: match, unmatch (append-only), the one-sided amount constraint, "no entry needed", audit.
4. Suggestions: the rules above, with unit tests on ambiguous and sign-reversed cases.
5. Reconcile: the reconciled check, the reconciliation report (book balance, bank balance, unmatched on each side) and the web screens.
6. Later and separate: MT940/CAMT.053 parsing, bank feeds, auto-accept, foreign-currency differences, a "create entry from this line" shortcut
   that calls the existing posting code.

## What this costs and what is deliberately not done

- No bank feeds, no payment initiation (sending money), no bank-specific parsers in the first slices. CSV only, so formats are the user's mapping.
- Reconciliation adds tables and a constraint trigger; it does not change posting, so existing finance behaviour and the hash chain are untouched.
- A person must resolve every difference; there is no automatic write-off.

## Open questions

- Which statement formats first after CSV (MT940, CAMT.053, OFX)? Needs a real sample from a pilot user.
- One bank account per ledger account, or several (a clearing account fed by multiple banks)?
- Should the exact-reference rule ever auto-accept, and who may switch that on?
- Is a different reconciler than importer required by default, or only an option for tenants that want it?
- How are bank charges and interest on a foreign-currency account handled with ADR 0033 exchange differences?
- Should the original file be kept (evidence for an auditor) and for how long?
- Does a reconciled statement lock the matched journal lines against reversal, or only warn?
