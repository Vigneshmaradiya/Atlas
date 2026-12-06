# 0014: Extensibility: how organisations build on Atlas

Status: accepted (design reviewed with the advisor). Direction and order, not a promise of dates.

## Goal and honest scope

Organisations should be able to adapt Atlas and build their own systems around it, the way SAP's custom fields, workflow and
partner ecosystem work. SAP took decades. This ADR fixes the order, ordered by risk, and what is deliberately not built yet.
An extension platform with few core modules is thin: sales and finance (plan Phase 3) are still needed and are tracked separately.

## The ladder (build in this order)

1. **Custom fields** on standard documents and master data (purchase orders, lines, products, suppliers). No code, configured per
   tenant, shown automatically on lists and forms.
2. **Configurable approval workflow.** Multi-step approvals by amount threshold or role, and a "My inbox". Policies are
   declarative data evaluated in Rust. Today's single approval with segregation of duties becomes step 1 of the default policy.
3. **Side-by-side extensions.** Tenants run their own code outside Atlas: signed webhooks driven by the outbox, and API clients
   using OAuth client credentials scoped by permission. This is how partner ecosystems work and the safe way to let
   organisations build their own systems.
4. **Deferred:** in-process custom logic in a Wasm/Wasmtime sandbox (fuel and memory limits, no network, capability-based host API)
   and user-defined custom objects. Trigger: repeated real demand for logic that cannot run as a webhook or an API client,
   after steps 1 to 3 exist and have been used.

## Rules extensions can never break

- Extensions go through Rust, row-level security and `inventory::post`. They never write tables or the ledger directly.
- Every change made by an extension is audited with the extension's own identity as the actor.
- Webhook delivery to tenant URLs blocks SSRF: reject private, loopback, link-local and cloud-metadata addresses, pin the resolved
  address so DNS rebinding cannot get past the check, refuse redirects.
- Payloads are signed (per-subscription HMAC plus timestamp) to prevent replay.
- External HTTP is not done inside the outbox dispatcher: a slow endpoint would hold up the claim and make unrelated handlers retry.
  The dispatcher writes per-subscription delivery rows; a separate delivery loop sends them with its own retries.

## Custom fields: design constraints (step 1)

- Values live in an `extensions jsonb` column on the document or master-data row. Definitions are a tenant table with RLS; changing
  them needs its own permission and an audit entry.
- Validation is in Rust against the tenant's definitions: type, required, options, length, decimal precision. Money and quantities
  are decimal strings, never JSON numbers.
- Line extensions freeze with the line after the draft stage (`po_lines_guard` compares row jsonb): intended, and tested.
  Append-only tables (receipts, ledger) accept extensions at insert only.
- A field marked required applies when creating or editing a draft, never retroactively to existing documents.
- A definition that holds data is deactivated, never deleted.
- OpenAPI exposes `extensions` as an open object; the UI reads definitions from a separate endpoint.

## UI consequence (now)

The data grid and form components are driven by column and field definitions held as data, not per-screen markup, so custom fields
render on any list or form with no per-screen code. Zod schemas for extension fields are built at runtime from the definitions.

## Not built

Everything above. This ADR is the plan; steps are separate PRs with their own tests.
