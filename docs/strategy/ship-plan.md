# Ship plan: from a good ERP to one people enjoy using

Status: plan, 2026-12-22. Goal: a self-hostable, free, open ERP with a first-class UI (docs/design/matys-direction.md) and a few
features that make people say "I did not expect that". Honest scope notes are in each item.

## Release 1 ("first users"): usable and safe to try

| # | Item | Why it matters | Notes |
|---|---|---|---|
| S1 | Warm design direction applied to the shell, Home, tables, forms (tokens first, then per-screen) | The user asked for Matys-level UI | Needs ADR (design 2), one PR for tokens, then per area |
| S2 | **Ask Atlas**: chat analyst over Atlas's own reports with visible reasoning steps and charts in answers | The most distinctive feature; AI is optional and never writes data | Builds on the AI settings + reporting layer; read-only tools only |
| S3 | **Dashboards from an answer**: pin to Home, share with a role, auto-refresh | "Dashboards when needed" | Uses saved reports; no new query language |
| S4 | **Company glossary** ("global context"): definitions of terms and metrics Atlas and Ask Atlas use | Makes answers consistent | A plain markdown document with versions and a diff view |
| S5 | **Briefing Home**: what needs attention today, with one-click actions | Daily-use hook | Rules, not AI: approvals, shortages, overdue, low stock |
| S6 | Print/PDF and e-mail for every document with signatures (extend PO's) | Documents leave the building | SMTP sending needs a config page and a test button |
| S7 | One-command install (docker compose), seeded demo, upgrade script, backup/restore drill | People can actually try it | Mostly exists; verify on a clean machine |
| S8 | Public landing page + docs site with real screenshots | Adoption | The page exists; refresh after S1 |

## Release 2: depth

Revaluation (in progress), e-invoicing and country packs, segregation-of-duties policy, attachments and archived PDFs, proof of delivery,
bank reconciliation, asset accounting, financial close cockpit, consolidation, mobile-friendly approvals, webhooks and API keys docs,
translations and RTL. Concepts: docs/design/paused-features-concepts.md.

## Working agreement for the agents

- One owner per area, own git worktree, own `npm ci`, own Rust target dir; no two agents run Playwright at once (shared ports and DB).
- Every PR: fmt, clippy -D warnings, tests, gen:api, tsc, lint, full e2e on a quiet machine; screenshots viewed at 1440 and 390, light
  and dark; checklist in docs/development/ui-review-checklist.md.
- Weekly usage limit resets stop agents mid-task; each agent hands back at PR milestones with exactly what is and is not verified.
- Never claim a compliance or certification the product does not have.

## Order of work

1. S1 tokens + shell + Home (UI agent) and S5 briefing (same agent, after tokens).
2. S2 Ask Atlas backend tools and chat UI (full-stack agent), then S3 dashboards, S4 glossary.
3. S6 e-mail sending; S7 install drill on a clean VM/container; S8 site refresh.
4. Release 2 items by value.
