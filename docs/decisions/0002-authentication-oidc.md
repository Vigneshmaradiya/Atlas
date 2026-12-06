# 0002 — Authentication: OIDC verified in Rust; Keycloak as the dev IdP

Status: accepted (1.5a implemented) (2026-12-06) · Blueprint: §3, §11, §17

## Decision
- The API verifies OIDC bearer JWTs itself: RS256, keys from the issuer's JWKS (cached, refetched when an unknown `kid` appears), checking `iss`, `aud`, `exp`.
- **Keycloak authenticates; Atlas authorizes.** Roles and permissions live in Atlas tables. The token only proves identity.
- The tenant comes from Atlas's `users` row, looked up by unique `(issuer, subject)`. A tenant claim in the token is never trusted.
- Keycloak (pinned version, committed realm export) is the dev identity provider in Docker Compose. The production IdP stays open behind the same verifier.
- Tests mint their own RSA keys and serve a static JWKS, so they need no Keycloak.
- No dev bypass (header, env flag, skip-auth path).

## Why not a homegrown token
A shared-secret (HS256) token is not OIDC (§3, §11), and its verifier would be thrown away when a real IdP arrives.

## Resolved
The `users` lookup runs on the owner connection (`atlas_identity::find_user`), keyed on unique `(issuer, subject)`; it is the only query that bypasses tenant context. `users` also has an RLS policy for `atlas_app`.

## Open
Production IdP choice. (Roles/permissions and Keycloak-in-Compose landed in 1.5b: migration 0004, realm at infrastructure/docker/keycloak/.)
