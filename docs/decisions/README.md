# Decisions

One file per material decision (architecture, a rule the code must keep, a dependency, a trade-off). Day-to-day work needs no ADR.

## Writing one

- Name it `NNNN-short-title.md`. Numbers are sequential with no gaps; the next free number is **0049**. Never renumber on your own.
- Start with `# NNNN: Title` and a `Status:` line (proposed, accepted, superseded by NNNN).
- Say the context, the decision, what it costs, and what is deliberately not done. Keep it short; link code and other ADRs by number.
- When a decision stops being true, change or remove the file in the same pull request and copy any still-true rule into the record that
  replaces it. Do not leave dead links: `scripts/check-adr-links.sh` checks them.
- Old numbers from before the pruning are translated in [RENUMBERED.md](RENUMBERED.md).

## Index

Foundations and governance: [0001](0001-tenant-isolation-rls.md) tenant isolation (RLS) · [0002](0002-audit-log-retention.md) audit log retention ·
[0006](0006-repository-governance.md) repository governance · [0007](0007-license-apache-2.md) Apache-2.0 and DCO ·
[0016](0016-free-local-checks.md) free local checks · [0024](0024-engineering-foundations.md) API hardening and metrics ·
[0009](0009-extensibility.md) extensibility · [0012](0012-sap-style-module-map.md) module map.

Procurement, stock, workflow: [0003](0003-purchase-order-rules.md) purchase orders · [0004](0004-goods-receipt-and-stock-ledger.md) receipts and ledger ·
[0005](0005-companies-and-permission-scope.md) companies and permission scope · [0008](0008-outbox-worker.md) outbox worker ·
[0011](0011-signed-webhooks.md) signed webhooks · [0039](0039-email-documents.md) e-mailing documents · [0041](0041-email-pdf-attachment.md) PDF attachment · [0018](0018-stock-valuation-and-posting.md) stock valuation · [0019](0019-workflow-engine.md) workflow engine · [0038](0038-document-dates.md) document dates.

Finance and tax: [0013](0013-finance-domain-review.md) finance review · [0015](0015-accounts-payable.md) accounts payable ·
[0017](0017-accounts-receivable.md) accounts receivable · [0020](0020-tax-engine.md) tax · [0028](0028-ledger-hash-chain.md) ledger hash chain ·
[0029](0029-fiscal-calendar-numbering.md) fiscal calendar and numbering · [0030](0030-multi-currency.md) multi-currency ·
[0033](0033-exchange-differences.md) exchange differences · [0032](0032-financial-statements-and-dashboards.md) statements and control tower · [0048](0048-bank-statement-import-and-reconciliation.md) bank reconciliation (proposed).

Identity, organisations, operations: [0021](0021-native-identity.md) native identity · [0025](0025-remove-keycloak.md) Keycloak removed ·
[0022](0022-organisations-and-domains.md) organisations and domains · [0026](0026-partner-network.md) partner network ·
[0023](0023-deployment.md) deployment · [0027](0027-upgrades.md) upgrades · [0046](0046-organisation-deletion.md) organisation deletion · [0047](0047-totp-mfa.md) TOTP two-step verification · [0042](0042-demo-mode.md) demo mode · [0043](0043-free-hosting-kit.md) free hosting kit · [0045](0045-hugging-face-space-demo.md) Hugging Face Space demo.

Web, reporting, AI: [0010](0010-nextjs-web-frontend.md) Next.js · [0031](0031-design-system.md) design system ·
[0034](0034-design-direction-2.md) design direction 2 · [0036](0036-dashboards.md) dashboards and reporting layer ·
[0014](0014-ai-integration.md) AI integration · [0035](0035-ask-atlas.md) Ask Atlas · [0037](0037-glossary.md) company glossary · [0040](0040-ai-providers-and-key.md) AI providers and key · [0044](0044-static-public-site.md) static public site.
