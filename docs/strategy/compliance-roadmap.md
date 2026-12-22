# Audit-readiness and compliance roadmap

Status: plan, 2026-12-12. Written from the owner's research notes on certification. Nothing here is a certification claim.

## What this is and is not

- Accounting law is national. There is no global certificate. Some countries clear invoices through a government API (India, Saudi
  Arabia, Italy), some require an accredited audit of the software (Germany, France), some only require good records and an
  online filing API (UK, US, Australia).
- Atlas is open source and self-hosted. Each deploying company is responsible for its own compliance. Atlas can be **audit-ready**:
  records that cannot be silently changed, exports auditors accept, and country packs. Atlas does not itself hold ISO 27001,
  SOC 2 or any national certificate, and must not say it does.
- A paid hosted service would need security certificates and local entities. That is a business decision for later, not a code task.

## Where Atlas stands (checked in the code on 2026-12-12)

| Requirement | State |
|---|---|
| No edits to posted ledger rows, correct by reversal | have: database triggers on stock movements, goods receipts, the audit log and posted journal entries |
| Tamper-evident audit trail (hash chain) | partial (foundation slice, ADR 0028): SHA-256 chains over posted journal entries and the audit log, `atlas-api audit verify-chain`, signed head export; no expert review; a database owner can rewrite a whole chain unless heads are exported |
| Gapless numbering per legal entity and fiscal year | partial (foundation slice, ADR 0029): fiscal years per company; invoices, credit notes, journal entries, receipts, payments and supplier invoices take `<prefix>-<year>-<seq>` at posting, per company and fiscal year, under a row lock (no gap after rollback, 200-way concurrency test); `atlas-api audit numbering` proves 1..N; posting needs an open fiscal year; per-country series rules are packs' business; no expert review |
| Segregation of duties | partial: order approval, requisitions and stock counts; no general policy across modules |
| Role-based access with who/when on every action | have: permissions, audit entries in the same transaction |
| Standard exports (SAF-T, UBL/Peppol, GST JSON) | missing |
| Country localisation as plugins | missing: tax engine exists (ADR 0020) but no country pack structure |
| Compliance test suite | missing |
| Security evidence (dependency audit, pen test) | partial |
| Change management | have: ADRs, signed commits, release checklist, changelog |

## Order of work (work packages O1 to O10 are in `product-plan.md`)

1. **O1 hash chain and verify command (foundation slice built: ADR 0028, `docs/operations/audit-chain.md`).** Biggest trust gain for the smallest change. Each posted journal entry and audit entry
   stores the hash of the previous one in its stream; `atlas-api audit verify-chain` recomputes and reports the first break.
   Honest limit: a database owner can rewrite the whole chain; the guarantee is detection when the chain head is exported or
   anchored elsewhere, so also add a periodic signed head export.
2. **O2 gapless numbering per fiscal year (foundation slice built: ADR 0029, `docs/operations/numbering.md`)**, with a concurrency and rollback test.
3. **O3 segregation-of-duties policy** across modules, configurable per organisation.
4. **O4 SAF-T export**, then **O5 UBL/Peppol**, each validated against the official schemas in tests.
5. **O6 localisation layer.** Choose the first country with the owner (decision needed: India GST, EU/Peppol or Saudi Arabia).
   Country packs are separate crates; credentials are the deploying company's own (bring your own credentials); Atlas never
   becomes a clearing intermediary.
6. **O9, O10** security and compliance test evidence alongside each of the above.

## Decisions that need the owner

- ~~First launch country for O6~~ decided 2026-12-12: no single country; region-neutral core with country packs (see `gap-analysis.md`).
- Whether a hosted offering is planned (changes which certificates matter).
- Each domain ADR for O1 to O6 stays "foundation slice, no expert review" until an accountant or auditor reviews it.

## Cost, from the owner's research (not verified by us)

Self-hosted open source: close to zero for the project itself. Formal national attestations, ISO 27001 and SOC 2 are paid by
the party who needs them (hosting provider, enterprise customer or a regional partner). The figures in the notes are estimates
from a chat answer and should be checked with a quote before anyone relies on them.
