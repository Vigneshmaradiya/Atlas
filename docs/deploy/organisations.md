# Organisations and their own addresses

Atlas can host many organisations on one installation, each with its own address (ADR 0022). The self-host kit in
`deploy/` already passes the settings below to the API (Atlas's own sign-in is the only identity mode, ADR 0021, 0051).

## Settings

| Variable | Meaning |
| --- | --- |
| `ATLAS_BASE_DOMAIN` | `example.com`: the organisation `acme` is served at `acme.example.com`. Empty means no subdomains. In development it is `localhost`. |
| `ATLAS_SIGNUP` | `closed` (default), `invite` or `open`. The hosted offering sets `open`. While **no organisation exists** the first one can always be created. |
| `ATLAS_SIGNUP_CODE` | The code people must send in `invite` mode. |
| `ATLAS_SIGNUP_LIMIT_PER_DAY` | New organisations per rolling 24 hours across the installation (default 200). Also 5 per client address per hour. |
| `ATLAS_DOH_URL` | DNS-over-HTTPS JSON endpoint used to check a custom domain's TXT record (default Cloudflare's). Only `_atlas-verify.<domain>` is sent. |
| `ATLAS_TRUST_PROXY` | Number of proxies in front (Caddy: `1`) so the per-address limits see the real client (ADR 0021). |

## Demo mode

For a public try-out server (ADR 0042). With `ATLAS_DEMO=1` and `ATLAS_SIGNUP=open`:

- Every organisation people create is deleted, with all its data, `ATLAS_DEMO_DAYS` (7) days later by the worker's hourly sweep. **That
  includes yours if you create it while demo mode is on**: nobody gets a permanent organisation by sign-up. Create yours first and run
  `atlas-api demo keep <address>` for it (or create it before you switch `ATLAS_DEMO` on). The sweep refuses to drop anything, and the API
  warns at start-up, while no permanent organisation exists, so a forgotten `keep` loses nothing.
- The banner is shown only for organisations that are demos: "deleted on <date>" for one that expires, "reset every night" for the shared
  one, nothing for yours.
- The sign-in page offers **Try with demo data**: a throw-away visitor account (role `sales_clerk`: it can create documents, not administer
  people or settings) in one shared demo organisation. Visitors share its data; `scripts/demo-reset.sh` rebuilds it.
- A banner in the app says the data is deleted after N days.

| Variable | Meaning |
| --- | --- |
| `ATLAS_DEMO` | `1` turns demo mode on. Unset: nothing changes. |
| `ATLAS_DEMO_DAYS` | Days an organisation or visitor account lasts (default 7). |
| `ATLAS_DEMO_MAX_ORGS` | Organisations that have not expired yet, at most (default 200). Past it, sign-up answers 503 "The demo is full right now". |
| `ATLAS_DEMO_MAX_USERS` | Visitor accounts that have not expired yet, at most (default 500). Past it, "Try with demo data" answers 503. |
| `ATLAS_DEMO_MAX_USERS_PER_ORG` | People one demo organisation may have (default 25). |
| `ATLAS_DEMO_ORG_SLUG` | The shared organisation's address (default `atlas-demo`; `demo` itself is reserved). Set it for the API, the worker and the reset command alike. |
| `ATLAS_DEMO_MAX_STARTS_PER_HOUR` | "Try with demo data" starts per hour across all addresses (default 300; also 10 an hour per address). |
| `ATLAS_DEMO_MAX_SIGNUPS_PER_HOUR` | Demo organisations made per hour across all addresses (default 60; also 5 an hour per address). |

**Set `ATLAS_TRUST_PROXY` (1 behind Caddy or a tunnel).** Without it every request looks like it comes from the proxy, so the per-address
limits cannot work and only the two hourly totals above protect the server. `scripts/install.sh --demo --trust-proxy N` sets it (the self-host kit defaults to 1, Caddy alone); the deploy Compose files pass it, and every `ATLAS_DEMO*` /
`ATLAS_SIGNUP` value, to both the API and the worker.

**The shared demo organisation** must exist before the button works (until then it answers 503 with a hint). Seed it with
`./scripts/demo-reset.sh` (Node 22+; the API running with `ATLAS_SIGNUP=open`; a few minutes). It seeds a new organisation through the API,
replaces the old shared one with it (`atlas-api demo replace`: one transaction, so a failure leaves the old demo as it was), so the old demo stays
usable while it runs. Run it every night so visitors'
changes are undone; on a server use `ATLAS_CLI="docker compose exec -T api atlas-api"` so it reaches the database from inside the stack (for the self-host kit simply
`./scripts/demo-reset.sh --selfhost`, which also seeds from a node container, so Node is not needed on the server):

```
0 3 * * *  cd /path/to/atlas && ATLAS_CLI="docker compose exec -T api atlas-api" ./scripts/demo-reset.sh >> /var/log/atlas-demo-reset.log 2>&1
```

`atlas-api demo replace <from> | drop [address] | adopt <from> | keep <address>`: `drop`, `adopt` and `replace` refuse an organisation that
does not expire (and is not the shared one) unless you add `--force`. Dropping an organisation switches the ledger guards off for one
transaction, which needs a **superuser** database user (the kit's `atlas` user is one). Each drop is logged by the worker
(`expired demo organisation dropped`); a failed one is logged at error level and retried at the next sweep.

## DNS and certificates

1. A wildcard record `*.example.com` and the bare name point at the server. A custom domain (`erp.acme.com`) is a CNAME or A record
   to the same server, plus the `_atlas-verify` TXT record shown in Administration > Organisation.
2. **Certificates.** A wildcard certificate needs the DNS challenge, which needs a Caddy build with your DNS provider's plugin
   (not in the stock image). The free path needs no plugin: Caddy's *on-demand TLS* asks the API `GET /domains/allowed?domain=...`
   before it requests a certificate, and the API says yes only for the main address, a real organisation under the base domain,
   or a verified custom domain. `deploy/Caddyfile` is wired this way. Let's Encrypt rate limits apply to new names; keep the
   `caddy_data` volume. If you build Caddy with a DNS plugin you can replace the catch-all site with `*.example.com { tls { dns ... } }`.
3. **Manual verification.** If the API cannot reach the DNS lookup service, an operator can check the record with `dig TXT
   _atlas-verify.erp.acme.com` and run `scripts/verify-domain.sh erp.acme.com`.

## Trying it locally

`*.localhost` resolves to your own machine in browsers, so no DNS is needed: start the API with `ATLAS_BASE_DOMAIN=localhost
ATLAS_SIGNUP=open`, open `http://localhost:5173/signup`, create `acme`, then use `http://acme.localhost:5173`.
