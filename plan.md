# Atlas ERP — Execution Plan

Derived from `atlas_erp_project_blueprint.md` (section refs: §). The blueprint wins on any conflict. Changes to it need an ADR and the user's OK (§16 step 7).

## 1. Decisions locked (blueprint §3, §4, §7)

- Rust modular monolith, one deployable; no microservices, K8s, Kafka, Redis, distributed SQL (§3, §10).
- Axum + Tokio + SQLx + PostgreSQL; React + TypeScript, Tailwind + shadcn/ui; OpenAPI contract.
- Python (FastAPI if HTTP) AI service. Reads ERP only via authenticated Rust tools; no direct writes to ERP tables (§3, §4).
- Rust owns validation, permissions and transactions. AI output is untrusted; AI works only through drafts and human approval (§1, §8).
- The ERP must work with AI off (§1, §8).
- DB rules (§7): UUID PKs, `tenant_id` on tenant-owned rows, `NUMERIC` for money and quantities (never float), FKs and CHECKs, append-only ledgers, RLS as defence in depth on top of query-level tenant scoping.
- Async work: Postgres transactional outbox plus a worker (§3).
- Docker Compose for local dev; structured logs plus OpenTelemetry foundations.
- Don't create empty crates for future modules. Add a domain crate when it is about to be built (§6).
- Working agreement (§16-17): explain before coding, small steps, tests per feature, update docs and ADRs, ask one focused question when a rule is ambiguous.

## 2. Open decisions — user to pick (record each as an ADR)

| # | Decision | Blueprint says | Need from user |
|---|----------|----------------|----------------|
| 1 | Auth/IdP | "OIDC-compatible; evaluate Keycloak" (§3) | Keycloak in Compose from day 1, or a minimal OIDC stub for dev first? |
| 2 | RLS mechanics | Tenant scoping in queries plus RLS (§7) | Per-transaction `SET LOCAL app.tenant_id` vs another approach. I recommend `SET LOCAL`. |
| 3 | OpenAPI generation | "OpenAPI" (§3) | Code-first (e.g. utoipa) vs spec-first. Affects the dependency list. |
| 4 | Frontend tooling | React + TS (§3) | Vite? Router and data-fetching lib? (not specified) |
| 5 | Document numbering | "safe under concurrency" (§7 #7) | Per-tenant sequence table with row lock vs Postgres sequences. |
| 6 | Over-receipt policy | Blocked unless an explicit policy allows it (§7 #5) | MVP: no over-receipt at all? |
| 7 | Multi-company in slice 1 | Milestone says "create a company" (§14) | One company per tenant at first, or many? |
| 8 | PO status model | "Explicit state transitions" (§7) | Proposed: draft → approved → partially_received → received / cancelled. Does PO approval belong in slice 1 or wait for Workflow? |
| 9 | Licence | Apache-2.0, confirm before public release (§12) | Defer. Keep the `LICENSE` file as a placeholder only. |
| 10 | Test DB strategy | Integration tests required (§14) | `sqlx::test` against the Compose Postgres is the default. |

## 3. Phase 0 — Understand and plan (§13)

Docs only, no feature code. Output goes in `docs/`:
1. Walkthrough of the procurement → inventory flow with one concrete example: PO of 100 units, a receipt of 60, then a retry of the same receipt. Covers the ledger vs balance projection and why idempotency matters.
2. ADRs for the decisions above as they get picked (`docs/decisions/`).
3. Acceptance criteria for the first milestone (copy §14's list into `docs/product/`).
4. Conventions: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, migration naming, error shape.
5. `CLAUDE.md` at the repo root. It carries the §17 working agreement and invariants so every session starts aligned.

## 4. Phase 1 — Platform foundation (§13), as small tasks

Each task: explain → design → implement → test → docs → next step.

- **1.1 Repo and workspace.** `git init`, `.gitignore`, a Cargo workspace with only `apps/api` plus the crates actually needed. Start with `platform/errors` and `infrastructure/database`, and add others when first used. Placeholder `LICENSE`/`README`. Copy the blueprint to `PROJECT_BLUEPRINT.md` (the name §18 expects); `CLAUDE.md` points at it.
  *Acceptance: `cargo build`, `cargo fmt --check` and `cargo clippy -- -D warnings` pass on the workspace; `.gitignore` excludes `target/` and `.env`; `apps/api` runs and exits cleanly (no server yet).*
- **1.2 Postgres + SQLx.** `docker-compose.yml` (Postgres), `database/migrations/`, connection pool, `sqlx migrate`, a health endpoint that checks the DB. *Acceptance: `docker compose up`, `cargo run`, `GET /health` returns 200 only when the DB is reachable.*
- **1.3 Errors + logging.** One API error type and a JSON error shape. `tracing` with structured logs and a request/correlation id.
- **1.4 Tenancy.** `tenants` and `companies` tables, tenant context extractor, RLS policies, and a **tenant-isolation test** (tenant A can't read tenant B). RLS is skipped for the table owner and superusers, so the app connects as a **separate non-owner role** (or tables use `FORCE ROW LEVEL SECURITY`), otherwise the isolation test passes while RLS does nothing. `SET LOCAL app.tenant_id` means every tenant-scoped request runs inside a transaction. Cross-tenant references are blocked with composite FKs on `(tenant_id, id)`, since RLS alone doesn't stop a bad cross-tenant FK insert.
- **1.5 Identity + permissions.** OIDC token validation (per decision #1), `users`, `roles`, `permissions` and the simplest RBAC check.
- **1.6 Audit.** `audit_logs` (actor, action, entity, timestamp, correlation id, change metadata), written in the same transaction as the change.
- **1.7 Web shell.** React + TS app with login and layout, API client from the OpenAPI spec.

## 5. Phase 2 — Procurement → Inventory slice (§13, §14)

Order, each with migration, domain, API, UI, tests:
1. Master data: products + units of measure, suppliers. Warehouses (organisation).
2. Purchase orders and items: create, state transitions.
3. Add the `outbox_events` table (the worker can wait). Goods receipt, **one transaction** (§9): validate PO and quantities → create receipt → append stock movements → update balance projection → update PO received quantities → write outbox event → commit.
4. Idempotency: `idempotency_keys` plus a unique constraint, so repeating a receipt creates no duplicate stock.
5. Views: stock balances, stock movement history, a basic dashboard.
6. Integration tests for the full workflow: failure leaves no partial state, duplicate request, over-receipt rejected, cross-tenant access denied.

**Done when** every §14 acceptance criterion holds and the project starts locally from documented instructions.

## 6. Later phases (one line each, blueprint order)

- **3 — Finance + sales:** chart of accounts, periods, journals (balanced, append-only, reversals), customers and sales orders, invoices and payments, procurement/inventory/finance integration. Needs domain review (§9).
- **4 — AI foundation:** Python service, provider abstraction, read-only authenticated tools, chat UI, conversation persistence, tool execution logs, permission tests, eval dataset.
- **5 — Governed AI workflows:** inventory insights, supplier comparison, draft POs, approval integration, document extraction, forecasting experiments, eval and monitoring.
- **6 — Broader ERP:** manufacturing/BOM, advanced valuation and finance, workflow config, integrations, HR/logistics, Wasmtime extensions, hardening.

## 7. Invariants checked on every task

1. Money and quantities use `NUMERIC` / `rust_decimal`, never floats.
2. All writes go through Rust domain validation, and the DB constraints back them up.
3. Every tenant-owned query is tenant-scoped, and RLS is on.
4. State changes write an audit record in the same transaction.
5. Ledgers (stock, journals) are append-only. Corrections are reversals.
6. Writes that can be retried carry an idempotency key.
7. AI never writes directly. It produces drafts that need approval, and Rust re-validates.
8. Tenant-owned rows can't reference another tenant's rows (composite FKs on `(tenant_id, id)`), and document numbers are generated safely under concurrency (§7 #6, #7).
9. No new dependency without a stated reason.
10. Never claim a check passed unless it was run.

## 8. First action once approved

Explain task 1.1 and get the user's OK, then do it. Open decisions are asked one at a time when their task comes up: #2 at 1.4, #1 at 1.5, #3 and #4 at 1.7, #5–#8 at Phase 2. None block 1.1–1.3.

## 9. Minimum dependencies for tasks 1.1–1.3

| Crate | Why |
|-------|-----|
| `tokio` | Async runtime (§3) |
| `axum` | HTTP framework (§3) |
| `sqlx` (postgres, uuid, migrate, rust_decimal, time/chrono) | DB access and migrations (§3); decimal support for `NUMERIC` |
| `serde`, `serde_json` | JSON request/response bodies and the error shape |
| `uuid` | UUID primary keys (§7) |
| `rust_decimal` | Money/quantities as exact decimals, never floats (§7) |
| `thiserror` | Typed error enums for `platform/errors` |
| `tracing`, `tracing-subscriber` | Structured logs (§3) |

Deferred until needed: OIDC/JWT crate (1.5), `utoipa` or other OpenAPI tooling (1.7 / decision #3), OpenTelemetry exporter, anything AI-related.
