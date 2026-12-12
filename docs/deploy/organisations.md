# Organisations and their own addresses

Atlas can host many organisations on one installation, each with its own address (ADR 0047). This needs native sign-in
(`ATLAS_IDENTITY=native`, ADR 0046). The self-host kit in `deploy/` still describes the Keycloak stack, where these routes answer
404, so treat this page as the plan for a native install.

## Settings

| Variable | Meaning |
| --- | --- |
| `ATLAS_BASE_DOMAIN` | `example.com`: the organisation `acme` is served at `acme.example.com`. Empty means no subdomains. In development it is `localhost`. |
| `ATLAS_SIGNUP` | `closed` (default), `invite` or `open`. The hosted offering sets `open`. While **no organisation exists** the first one can always be created. |
| `ATLAS_SIGNUP_CODE` | The code people must send in `invite` mode. |
| `ATLAS_SIGNUP_LIMIT_PER_DAY` | New organisations per rolling 24 hours across the installation (default 200). Also 5 per client address per hour. |
| `ATLAS_DOH_URL` | DNS-over-HTTPS JSON endpoint used to check a custom domain's TXT record (default Cloudflare's). Only `_atlas-verify.<domain>` is sent. |
| `ATLAS_TRUST_PROXY` | Number of proxies in front (Caddy: `1`) so the per-address limits see the real client (ADR 0046). |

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
