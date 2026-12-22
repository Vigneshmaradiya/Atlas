# 0009: Extensibility: how organisations build on Atlas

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

## Amendment: custom fields, first slice

- Step 1 starts with suppliers and products. Purchase orders and their lines come later because they bring the line-freeze
  trigger and append-only receipt rules, which need their own tests.
- Definitions are `custom_field_definitions` rows (`entity`, `key`, `label`, `kind`, `required`, `options`, `max_length`, `scale`,
  `position`, `active`). Kinds: text, decimal, date, boolean, select. `key` and `kind` never change; there is no delete, a
  definition is deactivated. Writing them needs `custom_field.write`; reading them needs the record's own read permission, so
  forms of people who cannot configure fields still show the fields. Every write is audited.
- Values are validated in Rust (`atlas_master_data::custom_fields`), which procurement can call later. A decimal is a string with
  at most `scale` places (default 2), never a JSON number. A date is `YYYY-MM-DD`. A select value is one of the options, and an
  option still stored on a record cannot be removed (409). Errors name the field by its label.
- Updates merge key by key; `null` removes a value. A deactivated field keeps its data and refuses new values.
- Master data has no draft stage, so "required" applies when a record is created. Existing records are never made invalid and a
  required value cannot be cleared by an edit.
- The UI schemas are not built with Zod: it is not a dependency, and native form constraints already give field-level messages.

## Amendment: custom fields on purchase order headers

- `purchase_order` is a third entity of `custom_field_definitions`; orders get an `extensions` column (migration 0023). Procurement
  now depends on `atlas_master_data::custom_fields`, as the first amendment anticipated, and calls the same `merge_extensions`.
- A draft is editable, so ADR 0009's rule applies in full: required fields are enforced when an order is created **and** when a
  draft is saved (`check_required`), never retroactively on documents that are not being edited. Updates merge key by key, `null`
  removes a value, and a required value cannot be cleared.
- Values freeze with the draft: `update_draft` already refuses other statuses, and a trigger (`po_extensions_guard`) refuses a
  change of `extensions` on any order that is not a draft, so no future code path can bypass it.
- Reading the definitions needs `purchase_order.read`, like the order itself. Create and update of definitions stay under
  `custom_field.write`.
- **Not built:** custom fields on order **lines** (they bring the line-freeze trigger, `po_lines_guard`, and need their own tests),
  a column in the order list, and fields on receipts (append-only: values would be set at insert only).
