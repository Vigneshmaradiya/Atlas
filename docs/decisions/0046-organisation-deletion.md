# 0046: Organisation deletion (and what "partner invitations" already is)

Status: accepted for the foundation slice, by the product owner's instruction. No legal, privacy or external security review; nothing
here is a compliance claim (no GDPR erasure, retention or similar assertion).

## Why

ADR 0022 listed "partner invitations between organisations" and "organisation deletion" as not built. Checking the code first: partner
invitations are built (ADR 0026, migration 0053: invite by email with a hashed single-use 14-day token, preview, accept, decline,
revoke, `partner_links` RLS with composite keys, audit, notification, pages `Partners` and `PartnerAccept`, tests in
`crates/domains/partners` and `apps/web/e2e/partner-network.spec.ts`). `Invitations.tsx` is the separate *user* invitation to join one's
own organisation (ADR 0021). So the real gap is **organisation deletion**, and this ADR adds only that. Nothing about partner
invitations changes except that deleting an organisation ends its partner links.

## Decision

- **Soft delete, not erasure.** `tenants.deleted_at` (migration 0073). Rows of the organisation are kept. Ledgers, stock movements,
  audit entries and documents are append-only (ADR 0001, 0002, 0028) and a hash chain (ADR 0028) must stay verifiable, so nothing is
  deleted from them and nothing is updated in them. A deleted organisation is simply unreachable. An operator may later purge the data
  with SQL after a retention period of their choosing; **no purge tool or retention timer is built here** (known limit).
- **Who and how.** `DELETE /organisation` with body `{ "confirm": "<the organisation's exact name>" }`. Needs `organisation.manage`
  (held by the standard `admin` role through `*`; the throw-away demo user does not hold it, ADR 0042). A missing or different
  confirmation is a 422 field error on `confirm`; the name is compared exactly after trimming, case-sensitively. The UI is a danger
  zone on Administration > Organisation: type the name, press Delete.
- **Atomic.** One tenant transaction: the audit entry `organisation.deleted` (the actor, the name) and the call to the `SECURITY DEFINER`
  function `organisation_delete()`. That function takes the tenant from `app.tenant_id` (never a parameter), locks the row, and in one
  statement group: ends every partner link (`partner_revoke`, so the counterparty is told and no message can follow), revokes every
  session of the organisation, removes custom-domain claims (so the names are free and no certificate is issued), deletes open join
  requests (they hold password hashes), and sets `deleted_at`. `EXECUTE` is granted to `atlas_app` only. Deleting twice is a 404
  (the organisation is no longer reachable by its own users).
- **Background work stops.** The worker's sweeps (due notifications, FX rates, idempotency purge) list only organisations with
  `deleted_at IS NULL` (migration 0075 gives the worker role a column grant on `deleted_at`). `organisation_delete()` (replaced in 0075)
  also switches off the organisation's webhook endpoints (their pending deliveries then fail as disabled) and marks unpublished outbox
  events published, which is what drives queued e-mail and webhook fan-out, so none of it runs afterwards.
- **A deleted organisation cannot sign in or be reached.** Every pre-tenant lookup refuses it: sign-in, refresh, forgot and reset
  password, token verification (`find_user`, which is how every request resolves its user, so an already issued access token stops
  working on the next call), join requests, user invitation acceptance, by-host, logo, and Caddy's `/domains/allowed`. All answer as if
  the organisation did not exist (the same generic 401 or 404).
- **The address stays reserved.** The slug is kept, so `slug_available` still says taken and nobody can claim a deleted company's name
  (the squatting threat of ADR 0022 does not get worse). Releasing it is an operator action in SQL.
- **Partners.** The counterparty sees the connection as revoked and receives a notification; messages already delivered stay in its own
  tables (append-only, ADR 0026). Pending invitations the organisation sent are revoked and their token hashes cleared.
- **Not reversible from the UI.** Restoring is an operator action: `UPDATE tenants SET deleted_at = NULL` (sessions stay revoked,
  partner links stay revoked, domains must be added again).

## Threat notes

- **A stolen admin session deletes the company.** Mitigated by the typed name (a script or a mis-click cannot do it by accident) and the
  audit entry; not by re-entering the password. Data is kept, so the worst case is recoverable by the operator.
- **Cross-organisation deletion.** The tenant comes from the caller's user row; the function reads `app.tenant_id` only. A test proves
  another organisation is unaffected and cannot call it for someone else.
- **Enumeration.** A deleted organisation answers exactly like an unknown one.

## Known limits

No purge, no retention timer, no data export on deletion, no cooling-off period, no re-authentication; the slug stays taken; a user
belongs to one organisation, so deleting it leaves those people with no organisation (their email stays used until an operator acts).

## Consequences

New migration `0073_organisation_deletion.sql` (column, function). Rust: `atlas_onboarding::organisation::delete`, route
`DELETE /organisation`, filters in `atlas_identity`. OpenAPI and web client regenerated; Administration > Organisation gains the danger zone.
