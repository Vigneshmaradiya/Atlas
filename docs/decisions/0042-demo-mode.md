# 0042: Demo mode (expiring organisations and "Try with demo data")

Status: accepted. Builds on ADR 0021 (native identity) and 0022 (organisations). Built: migration 0072, `atlas_identity::native::demo`,
`POST /demo/try`, `atlas-api demo ...`, `scripts/demo-reset.sh`, the sweep in the worker, the banner and the sign-in button.

## Context

An owner who puts Atlas on a free host wants strangers to look at it without any e-mail server and without the owner cleaning up after
them. Sign-up already exists (open, per-address and daily limits) but nothing it makes ever goes away, and a visitor has to invent an
organisation, a password and a setup wizard before seeing a single screen.

## Decision

One switch, `ATLAS_DEMO=1`. With it unset nothing changes: no column below is ever written, the endpoint answers 404, the web app shows
neither the button nor the banner.

- **Expiring organisations.** "Create your organisation" keeps working (`ATLAS_SIGNUP=open`). In demo mode an organisation made through
  it gets `tenants.expires_at = now() + ATLAS_DEMO_DAYS` (7) and `tenants.max_users` (`ATLAS_DEMO_MAX_USERS_PER_ORG`, 25). The worker's
  hourly sweep drops every organisation past `expires_at`, whole. **Nobody gets a permanent organisation by sign-up in demo mode, not even
  the first**: an exemption for "the first" would hand a permanent, uncapped organisation to the first stranger whenever the sweep had
  emptied the installation. The operator's own organisation is made permanent with `atlas-api demo keep <address>` (or created before
  demo mode is switched on). To keep a forgotten `keep` from deleting the operator's data, the sweep refuses to drop anything while no
  permanent organisation (other than the shared demo one) exists, and the API warns at start-up.
- **One shared demo organisation, throw-away users.** The operator seeds one organisation (`scripts/demo-reset.sh`, which wraps the
  seed-demo tool) at the address `ATLAS_DEMO_ORG_SLUG` (default `atlas-demo`; `demo` itself is already a reserved address). The sign-in
  page's "Try with demo data" calls `POST /demo/try`, which creates a user in that organisation with no password and an
  `users.expires_at` of now + `ATLAS_DEMO_DAYS`, and signs them in. No form, no e-mail. Visitors share the organisation's data (the banner
  says so); the nightly reset restores it.
- **The visitor's role is `sales_clerk`**, a standard role. It was chosen as the least-privileged standard role that still lets a visitor
  create real documents (customers, quotations, sales orders, deliveries, draft customer invoices, saved reports) and read every
  module, while holding none of `user.write`, `user.read`, `role.write`, `organisation.manage`, `audit.read` or any posting
  permission (journals, payments). `viewer` cannot create anything; `buyer`, `accountant` and `storekeeper` reach into money or stock
  postings. A test asserts the permission set.
- **An expired visitor is refused like any unknown token.** `find_user` does not return a user past `expires_at`, so the API answers the
  standard 401; the refresh token and sign-in refuse too. The row stays (audit entries refer to it and are append-only); it disappears
  when the shared organisation is rebuilt.
- **Dropping a tenant.** Ledgers, the audit trail and most documents are append-only and tied together by foreign keys, so no row by row
  delete can work. `drop_tenant` runs one transaction on the owner pool: it locks the tenant row (`FOR UPDATE`, so a concurrent sign-in
  or insert waits and then fails), revokes the organisation's sessions, `SET LOCAL session_replication_role = replica` (guards and
  foreign-key checks off for that transaction only), then `DELETE ... WHERE tenant_id = $1` from every table the catalogue shows with a
  column named `tenant_id` (so tables added later are included), then the tenant. All or nothing; repeating it is a no-op. **It needs a
  superuser database user**, which the self-host kit has; otherwise the drop fails with a plain message and the sweep logs it and tries
  again. The log line is the audit record, since the organisation's own audit trail goes with it. A test fails if a table ever points at
  `tenants` under another column name, so nothing is left behind or wiped by accident.
- **The partner network is the one place organisations share rows, and a survivor keeps everything it has.** Dropping X never touches
  another organisation's rows. Messages are kept (migration 0072 drops the two foreign keys from `partner_messages` to `tenants`;
  row-level security still limits who reads them), the survivor's link to X is marked `revoked` with its pointer to X set to NULL, and a
  message whose two organisations are both gone is deleted. The alternative, deleting the messages, would break the survivor's inbox
  and incoming orders, which reference them.
- **Bounds.** Sign-up keeps its per-address (5 an hour) and daily limits. New: live demo organisations at most `ATLAS_DEMO_MAX_ORGS`
  (200, sign-up answers 503 "The demo is full right now"); live visitor accounts at most `ATLAS_DEMO_MAX_USERS` (500, 503); at most 10
  visitor starts per address an hour (429) and `ATLAS_DEMO_MAX_STARTS_PER_HOUR` (300) in total, and `ATLAS_DEMO_MAX_SIGNUPS_PER_HOUR` (60)
  demo organisations in total (the totals still work when no client address is usable, see `ATLAS_TRUST_PROXY`); a honeypot field like sign-up's; and a per-organisation user ceiling enforced by a
  trigger on `users` (SQLSTATE 53400, shown as a 409 with its message), so no code path that adds a user can skip it. Every cap is
  checked under a database advisory lock: a visitor start takes the lock first, counts the attempts (per address and in total), records
  its own attempt in the same transaction and keeps the lock to the commit, so a burst of simultaneous starts cannot all see room;
  the trigger is a deferred constraint trigger, so it runs at commit and takes a per-organisation lock before it counts: of two
  transactions adding a user at the same moment, the second counts after the first has committed and fails. A visitor's address is `visitor-<12 hex>@demo.invalid`, retried once on
  a clash.
- **One visitor cannot use up everyone's API allowance.** The per-minute API limit is per organisation (ADR 0024), and all visitors
  share one organisation, so in demo mode the limit is keyed by user instead. The cost: no ceiling for the shared organisation as a
  whole beyond the per-user one times the number of live visitors (at most `ATLAS_DEMO_MAX_USERS`).
- **The shared organisation cannot be claimed through sign-up.** `demo` is reserved by the address rules, and in demo mode the
  configured address is refused too. The seed makes an ordinary (expiring) organisation under a temporary address and
  `atlas-api demo replace <address>` drops the old shared organisation and renames the new one to the shared address, clears its expiry
  and removes the seeded accounts' passwords (they are in the repository), so the only way in is the button. It is one transaction, so a
  failure leaves the old demo as it was; the reset script seeds first, so the old demo stays usable while the seed runs, under a
  temporary address with a random suffix (the seed's password is public, so the address must not be guessable). Adopting also switches off
  everything that could be live in the organisation, whoever put it there: webhooks are deactivated, e-mail and AI settings, custom
  domains, queued mail and reset links deleted, open invitations and partner invitations revoked, join-by-address turned off. `drop`, `adopt`
  and `replace` refuse an organisation that does not expire (and is not the shared one) unless `--force`.
- **`GET /signup/config`** gains `demo_days` (absent unless demo mode is on), for the sign-in button. **`GET /me`** gains `demo`
  (`shared`, or `expiring` with its date; absent for any other organisation), so the banner says only what is true of the caller's own
  organisation: the operator's has none.

## Costs and what is not done

- Visitors can read and change each other's records in the shared organisation. It is a demo; the banner and the nightly reset say so.
- Sign-up in demo mode has no e-mail check, as before. The caps, not identity, bound abuse.
- Dropping needs a superuser connection; a managed database without one cannot expire organisations (nothing breaks; they just stay).
- The sweep fails closed: if it cannot tell whether a permanent organisation exists (a database error) it drops nothing. The API and the
  worker read the shared address through one function, so they cannot disagree about which organisation is the shared one.
- Sweeping runs whether or not demo mode is still on: an organisation that was promised an expiry is still dropped (given a permanent one exists).
- No per-visitor private sandbox (a copy of the demo per visitor): too heavy for a free host.
- The expired visitor rows stay until the reset. Cap counts ignore them.
