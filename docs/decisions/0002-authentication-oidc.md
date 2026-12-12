# 0002 — Authentication: tokens verified in Rust (superseded by 0051: Atlas issues them itself)

Status: accepted (1.5a implemented) (2026-12-06) · Blueprint: §3, §11, §17

## Decision
- The API verifies OIDC bearer JWTs itself: RS256, keys from the issuer's JWKS (cached, refetched when an unknown `kid` appears), checking `iss`, `aud`, `exp`.
- **The identity provider authenticates; Atlas authorizes.** Roles and permissions live in Atlas tables. The token only proves identity.
- The tenant comes from Atlas's `users` row, looked up by unique `(issuer, subject)`. A tenant claim in the token is never trusted.
- An external identity provider ran in Docker Compose for dev; it was replaced by Atlas's own sign-in ([0046](0046-native-identity.md), 0051).
- Tests mint their own RSA keys, so they need no identity service.
- No dev bypass (header, env flag, skip-auth path).

## Why not a homegrown token
A shared-secret (HS256) token is not OIDC (§3, §11), and its verifier would be thrown away when a real IdP arrives.

## Resolved
The `users` lookup runs on the owner connection (`atlas_identity::find_user`), keyed on unique `(issuer, subject)`; it is the only query that bypasses tenant context. `users` also has an RLS policy for `atlas_app`.

## Open
Production IdP choice. Closed by 0051. (Roles/permissions landed in 1.5b: migration 0004.)
