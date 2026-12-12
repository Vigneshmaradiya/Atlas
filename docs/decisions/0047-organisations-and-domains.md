# 0047: Organisations, self-service sign-up and per-organisation addresses

Status: accepted for the foundation slice, by the product owner's instruction. There has been no legal or privacy review, no external
security review, and nothing here is a compliance claim (no SOC 2, ISO 27001, GDPR or similar assertion).

## Why

The goal: any company can use Atlas for its own people, with its own onboarding, at its own address (`acme.<base domain>`, or its own
`erp.acme.com`), the way an SAP tenant has its own URL. Until now a tenant could only be made by an operator with SQL
(`scripts/create-first-admin.sh`).

## Decision

- **Tenant = organisation.** No new concept: the existing `tenants` row is the organisation, and everything keeps flowing through
  `begin_tenant` and row-level security.
- **Slug.** `tenants.slug`: unique, 3 to 40 characters, `[a-z0-9-]`, starting and ending with a letter or digit. Reserved names
  (`www app api admin id login static mail ...`, list in `atlas_identity::org::RESERVED` and in the SQL function
  `atlas_slug_reserved`, a test keeps the two equal) are refused by the API and by a CHECK constraint. Existing tenants are
  back-filled from their name; the column stays nullable because `create-first-admin.sh` inserts a tenant without one (it then has no
  subdomain until an administrator sets a slug in Administration > Organisation). A slug can be changed: the old address stops working
  at once and nothing redirects (the page warns). Releasing a slug lets anyone claim it (squatting threat below).
- **Addresses.** `acme` is served at `acme.<ATLAS_BASE_DOMAIN>`. The subdomain is *derived* from the slug and the base domain, not
  stored (a rename moves it atomically, and there is no stale row). In development `ATLAS_BASE_DOMAIN=localhost` and
  `http://acme.localhost:5173` works in browsers because `*.localhost` resolves to loopback. **Deviation from the brief:**
  `tenant_domains` has no `kind` column (only custom domains are stored) and no `primary` flag (nothing consumes it yet).
- **Custom domains.** `tenant_domains (tenant_id, domain, verify_token, verified_at)`, RLS plus the usual composite key. An administrator
  adds `erp.acme.com`, then publishes a DNS TXT record `_atlas-verify.erp.acme.com` whose value is the random token, then presses
  Verify. Several organisations may *claim* a name, but only one may *verify* it (unique index on verified domains), and only
  verified domains resolve. A domain under the base domain, an IP address and `localhost` are refused. At most 5 per organisation.
- **DNS lookup without a new dependency.** `hickory-resolver` is not vendored and `tokio::net::lookup_host` cannot read TXT records.
  Adding a resolver crate for one lookup was not justified, so the API asks a **DNS-over-HTTPS** JSON endpoint with `reqwest`
  (already a dependency of `atlas-identity`, where the lookup lives): `ATLAS_DOH_URL`, default
  `https://cloudflare-dns.com/dns-query`. Only the name `_atlas-verify.<domain>` is sent to that service, over TLS; an air-gapped
  install sets `ATLAS_DOH_URL` to an internal resolver or uses the manual path: `scripts/verify-domain.sh <domain>` marks it verified
  from the database (the operator is the "platform admin" here; there is no platform-admin role or UI).
- **Host to organisation (before sign-in).** `GET /organisations/by-host?host=...` returns only `{name, slug, has_logo}` (or 404). It
  uses the owner pool on purpose, exactly like sign-in (ADR 0046): one lookup keyed on a unique value (the slug, or a verified
  domain), the three public columns, at most one row. The *browser* sends the host it is on (the Next server's `/api` rewrite hides
  the original `Host` header from the API, and we do not want to rely on a header anyway). **The result is used for exactly two
  things: showing the organisation's name and logo on the sign-in page, and narrowing the sign-in lookup to that organisation.**
  It never authorises anything: every API call still authorises from the token's user row, and the host is never consulted after
  sign-in. A forged host can at worst show another organisation's public name (already public through slug check) or make a sign-in fail.
- **Sign-in scoped by host.** `POST /auth/login` takes an optional `organisation` (the slug). When present, the credential lookup also requires
  that tenant; a person of another organisation gets the same generic 401 as a wrong password. Without it (the bare base domain) sign-in works
  as before. **One email still belongs to one organisation** (`users_email_unique (issuer, lower(email))`, ADR 0046): the same
  person in two organisations needs two addresses for now.
- **Self-service sign-up.** `POST /signup` (public) creates, in **one owner transaction**: the tenant, the standard roles
  (`atlas_seed_standard_roles`), the first administrator with a native credential, the audit entry and a session. It either
  all happens or nothing does. **Deviation from the brief: no company is created.** The setup wizard (`/setup`, ADR 0037) creates the
  first company and refuses an organisation that already has one, so a pre-made company would skip the wizard; the person lands on
  the wizard instead. `GET /signup/slug-available?slug=` backs the live check; `suggest_slug(name)` proposes one.
- **Who may sign up** (`ATLAS_SIGNUP`): `closed` (default; a self-hosted install is never accidentally open), `invite` (the request
  must carry `invite_code` equal to `ATLAS_SIGNUP_CODE`; without a code configured it behaves as `closed`) and `open` (the hosted
  offering sets it). **Bootstrap:** whatever the mode, sign-up is accepted while *no organisation exists yet*, so a new install can
  create its first one from the browser; it is single use except for simultaneous requests (two first sign-ups arriving together can both
see no organisation and both succeed), so create the first organisation right after installing. Existing installs, which
  have tenants, stay closed. `create-first-admin.sh` keeps working unchanged.
- **Abuse limits.** Per client address: 5 sign-ups per hour (same trusted-proxy rules as sign-in, ADR 0046; skipped when no real
  client address is known). Globally: `ATLAS_SIGNUP_LIMIT_PER_DAY` (default 200) new organisations per rolling 24 hours, counted from
  `tenants.created_at`. A hidden honeypot field (`website`) must be empty. No CAPTCHA.
- **Email verification is skipped, and so is `auto`.** There is no mailer beyond `mail_outbox`, which only an operator reads, so a
  person cannot complete a verification link. `users.email_verified_at` is added (always null for now) so the flow can arrive later without
  a migration, and no "verify your email" banner is shown. Because of that, join policy `auto` cannot be selected in the UI or the
  API (422 with an explanation). The join function itself already implements `auto` for a verified email, and is tested with a
  verified flag, so enabling it later is a one-line change in the handler.
- **Joining an existing organisation.** Administration > Organisation sets `allowed_email_domains` (for example `acme.com`), a
  `join_policy` (`none`, `request`, `auto`) and a default role. On `<slug>.<base>` the sign-in page offers "Request access":
  `POST /organisations/{slug}/join-requests` (public, rate limited like sign-up) stores a *request* (name, email, an argon2 hash of the
  chosen password) when the policy is `request` and the email's domain is allowed. No user exists yet, so the person cannot sign in.
  An administrator approves it in Administration > Users > Pending (`user.write`): that creates the user with the default role in one
  transaction. Rejecting keeps the row as `rejected`. Policy `none`, a foreign domain and a wrong slug all answer the same 422, so the
  endpoint reveals nothing about domains or policy.
- **Caddy.** A wildcard certificate needs a DNS challenge and therefore a DNS-provider plugin for Caddy, which is not part of the
  stock image. The free path is **on-demand TLS**: Caddy asks `GET /domains/allowed?domain=...` (public, no body) before it
  obtains a certificate for a new name, and the API answers 200 only for the main host, `<known slug>.<base>` and verified custom
  domains, else 404. `deploy/Caddyfile` wires `on_demand_tls { ask ... }` and a catch-all `https://` site. A wildcard DNS record
  `*.example.com` still has to point at the server. Operators who prefer one wildcard certificate can build Caddy with their
  DNS plugin and replace the catch-all site (documented in `docs/deploy`).
- **Public logo.** `GET /organisations/{slug}/logo` serves the branding logo without sign-in (so the sign-in page can show it), with a
  sandboxing Content-Security-Policy and `nosniff`. An organisation that does not want that does not upload a logo.
- **Not built here:** partner invitations between organisations (ADR 0050), SMTP, MFA, billing and plans, organisation deletion,
  moving a user between organisations.

## Threat notes

- **Slug squatting.** Anyone can claim a free, non-reserved slug, including a company's name before the company does. Mitigations: the
  reserved list, the sign-up limits above and the operator's ability to rename a slug in SQL. There is no trademark or ownership check.
  A freed slug can be taken by someone else, and links to the old address then reach another organisation's sign-in page.
- **Custom domain takeover.** Anyone can claim a name, but only the party that can publish the TXT record at `_atlas-verify.<name>` can
  verify it, and the first verifier wins. A domain whose DNS later changes hands, or whose record is left in place, stays verified
  until an administrator removes it (no re-check yet). A dangling CNAME on the customer's side is the customer's risk.
  The DoH answer is trusted as returned by the configured service.
- **Host-header spoofing.** The host only chooses which organisation's name and logo the sign-in page shows and narrows the
  sign-in lookup. A spoofed or wrong host cannot grant access, cannot select a tenant for an authenticated call (the tenant is
  always the user row's), and the generic error does not tell whether the account exists in another organisation.
  `/domains/allowed` and `by-host` do reveal that a slug or verified domain exists: that is public by design.
- **Sign-up abuse.** Bots can create organisations up to the daily cap (a deliberate denial-of-service limit on the hosted offering: the
  cap protects the database, and costs real sign-ups once exhausted). The per-address limit does not apply behind a proxy that sets no
  trusted header. Sign-up confirms that an email is already registered (409); this is an enumeration oracle bounded by the
  per-address limit. No email ownership is proven, so an organisation can be created with someone else's address (they receive nothing,
  as no mail is sent). Argon2 hashing on sign-up costs CPU: the limits bound it.
- **A first-run window.** While a fresh install has no organisation, anyone who reaches it can create the first one. Create it
  straight after installing, or keep the install private until then.
- **Join enumeration.** The join endpoint answers 409 when the email already has an account in that organisation, which tells a
  caller with an allowed-domain address that the account exists (bounded by the per-address limit). An email registered in
  *another* organisation can still file a request (row-level security hides it from the check); approval then fails with 409.
  Approving also requires the approver to hold every permission of the default role (the rule every role grant keeps), and the
  default role is re-checked for management powers at approval time.
- **Join requests** store an argon2 hash for as long as the request is open. Domain rules are a convenience, not proof of
  email ownership, which is why `auto` stays off.
- **No tenant data is reachable through these public endpoints** except the three public columns above; all tenant tables keep RLS, and
  the new ones (`tenant_domains`, `join_requests`) have it with composite keys.

## Consequences

- New migration `0052_organisations.sql`: `tenants` gains `slug`, `join_policy`, `join_role_id`, `allowed_email_domains`;
  `users.email_verified_at`; tables `tenant_domains` and `join_requests`; permission `organisation.manage` (admins get it through the
  standard-role seed); `login_attempts.kind` accepts `signup`.
- New env: `ATLAS_BASE_DOMAIN`, `ATLAS_SIGNUP`, `ATLAS_SIGNUP_CODE`, `ATLAS_SIGNUP_LIMIT_PER_DAY`, `ATLAS_DOH_URL`. All of it is native-identity only:
  with `ATLAS_IDENTITY=keycloak` these routes answer 404.
