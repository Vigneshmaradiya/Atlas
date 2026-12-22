# 0029: Fiscal calendar and gapless numbering of legal documents

Status: accepted for the foundation slice (product plan O2 and Q2), by the product owner's instruction. **No compliance claim
for any country or standard.** No accountant, auditor or tax adviser has reviewed it.
Source: `docs/strategy/compliance-roadmap.md`, `docs/strategy/gap-analysis.md`, ADR 0013 (finance), ADR 0028 (ledger chain).

## Context

Many jurisdictions expect invoices and ledger vouchers to be numbered in an unbroken sequence per legal entity, usually per
fiscal year, with the year recognisable in the number. Atlas numbered every document from `next_number` at the moment the
**draft** was created, one counter per `(company, document type)`. A draft that was edited away, never posted, or whose
transaction rolled back after the counter moved (the counter row is rolled back too, so rollbacks do not leave gaps; abandoned
drafts do) leaves a hole in the series of posted documents. Journal entries and documents are never deleted, so an abandoned draft
holds its number for ever. The counter also never restarted and knew no fiscal year.

## Decision

1. **Fiscal years.** New table `fiscal_years (tenant_id, company_id, id, label, start_date, end_date, status open|closed,
   closed_by, closed_at)` with composite FKs, RLS, unique label per company and **no overlap per company** (a trigger that
   takes a per-company advisory lock then tests overlap; an exclusion constraint would need the `btree_gist` extension, which
   this project avoids). Contiguity (a gap between two years) is *not* enforced: the API reports it as a warning on the list.
   `fiscal_periods.fiscal_year_id` (nullable) links a period to its year. The migration builds years for existing companies from
   their existing periods (calendar year of the first period's start; a period that crosses into the next calendar year extends
   the year). `create_period` links the period to the year that contains it; if the company has no year around that date it
   creates the year that contains the period's start, from the organisation's fiscal-year start month (January when none is set;
   `shortcut:` documented in code; onboarding creates the real year first). A period that straddles an existing year's boundary
   is refused (422); a period that fits no year that can be made without overlap is left unlinked, and posting into it is refused
   (409) until a fiscal year is created.
2. **Posting needs an open year.** Every posting of a legal document (list below) requires its posting date to fall inside a fiscal
   year of the company whose status is `open`; otherwise 409 naming the date and the company. This is checked in the same
   transaction that allocates the number. Closing a year is refused while any period overlapping it is open (the period lock is
   reused, not duplicated); closing and reopening each write an audit entry. Reopening is a separate permission
   (`period.reopen`, the permission already used to reopen a period); create and close use `period.close`.
3. **Legal series** (numbered per company **and fiscal year**, format `<prefix>-<year label>-<6+ digit sequence>`, e.g.
   `CI-2026-000123`, `JE-2026-27-000045`; prefixes unchanged so existing prefixes stay recognisable):
   | Document | `doc_type` | prefix | year taken from |
   |---|---|---|---|
   | Customer invoice | `customer_invoice` | `CI` | invoice date |
   | Credit note (the void of a posted customer invoice) | `credit_note` | `CN` | date of the reversing entry |
   | Journal entry | `journal_entry` | `JE` | entry date |
   | Customer receipt | `customer_receipt` | `RC` | receipt date |
   | Supplier payment | `supplier_payment` | `PAY` | payment date |
   | Supplier invoice (our internal booking number; the supplier's own number is kept as `supplier_invoice_number`) | `supplier_invoice` | `SI` | invoice date |

   Not legal series, unchanged (`next_number`, per company, never restart): sales order, quotation, delivery, purchase order,
   goods receipt, requisition, stock transfer, stock count, reservation, production order. Whether a country requires more (for
   example delivery notes) is a country pack's business, as are per-country series rules (separate series per branch or
   document kind, other year labels, prefixes, mandatory formats). This slice supplies the mechanism, not any country's rule.
   There was no credit note document before; "void" (a reversing entry) is the correction, so the credit note number is taken at
   void time and stored in `customer_invoices.credit_note_number`.
4. **The number is taken at issue, not at creation.** A draft carries a placeholder `DRAFT-<12 hex of its id>` (unique, not a
   counter value, so drafts never consume the series). The number is assigned inside the posting transaction, after validation
   and immediately before the status change, by the SQL function `atlas_next_legal_number`. If anything after it fails the whole
   transaction rolls back, **including the sequence row**, so a failed posting leaves no gap. A posted, void or cancelled document keeps its
   number for ever: the correction is a reversal or credit note, never reuse or deletion. Voiding takes a *new* journal number
   for the reversing entry and a credit note number; the invoice keeps its own.
5. **Serialisation and lock order.** A sequence is one row in `document_sequences`, now keyed
   `(tenant, company, doc_type, fiscal_year_id)` (`UNIQUE NULLS NOT DISTINCT`; `fiscal_year_id` is NULL for the non-yearly types,
   which keep today's behaviour). The function takes the row with an upsert and so holds its lock until commit: postings in one
   company and year queue behind each other, which is the price of "no gaps" (stated, not hidden). To avoid a new deadlock with
   the audit chain (ADR 0028 locks the audit head, then the journal head), the function first locks the audit head
   (`ledger_chain_lock`), so the order is always **audit head, sequence row, journal head**. It is `SECURITY DEFINER`, reads the
   tenant from `app.tenant_id` and checks the company and year belong to it.
6. **Existing data.** Old numbers (`CI-000001`) are never renamed. Documents that were already posted keep them; drafts that
   exist at migration time **keep the number they already have** and are not renumbered when posted (the placeholder rule only
   applies to drafts created afterwards). The year-aware series start at 1 per fiscal year from the migration; the old
   `CI-000001` and new `CI-2026-000001` cannot collide because the shapes differ. The numbering audit reports legacy-format numbers
   as a count, not as an exception.
7. **Proof.** `atlas-api audit numbering [--tenant] [--company] [--json]` and `GET /audit/numbering/status` (permission
   `audit.read`) check, for every legal series and fiscal year: the numbers parsed from the documents form `1..N` with no gap and
   no duplicate (duplicates are counted on the parsed integer, so `…-000003` and `…-0000003` are found even though the unique
   constraint cannot see it), and `N` equals the counter. Deleting the *last* document is therefore found too. Exit code 1 on any
   exception.

## Consequences

- Drafts show `DRAFT-xxxxxxxxxxxx` until posted; screens show whatever the API returns. Fixtures that assumed a number at creation
  now read it after posting.
- Posting requires a fiscal year: a company must have one (created with its first period or through the new endpoints).
- The primary key of `document_sequences` changes; an older binary that runs `next_number` against the new schema fails its
  `ON CONFLICT`, so this migration is not roll-back-compatible with the previous release (acknowledged in the file; `next_number`
  is updated in the same change).
- `fiscal_years` close does not stop a *draft* being created in a closed year; posting is what is refused.

## Not done

Per-country rules, per-branch series, a database-level (trigger) backstop for the open-year rule on `journal_entries`, delivery
notes as a legal series, automatic year-end rollover and balance carry-forward, and any expert review.
