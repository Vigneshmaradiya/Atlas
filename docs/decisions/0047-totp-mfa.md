# 0047: TOTP second factor for native sign-in

Status: accepted for this slice, by the product owner's instruction. No external security review; nothing here is a compliance claim.
Extends 0021 (native identity), which listed MFA as not yet built.

## Why

A password alone is the only thing between the internet and an organisation's ledger. A time-based one-time code (an authenticator app on the
person's phone) is the smallest second factor that needs no email, SMS or vendor, which suits a self-hosted install.

## Decision

- **Algorithm: RFC 6238 TOTP over RFC 4226 HOTP**, HMAC-SHA1, 6 digits, 30 second step, 20-byte random secret. SHA-1 is what every
  authenticator app supports by default; HMAC-SHA1 is not affected by the collision attacks on SHA-1. The code is accepted for the
  current step and one step either side (clock drift of up to 30 seconds). The RFC 6238 test vectors are unit tests.
- **Dependency: none new to the lockfile.** HMAC comes from `ring` (`HMAC_SHA1_FOR_LEGACY_USE_ONLY`, the name is ring's warning, not a
  weakness for this use), already used by `atlas-ai` for AES-GCM; `atlas-identity` now lists it directly. A TOTP crate was rejected: the
  algorithm is 10 lines and a new crate is more supply chain than that. Base32 (RFC 4648) is a 15 line helper. `atlas-identity` also
  depends on `atlas-ai` for `Vault` (the same dependency `atlas-email` already has; no cycle).
- **Storage.** `user_mfa` (one row per user, tenant table, RLS, composite FK): the secret sealed by `Vault` (AES-256-GCM, key
  `ATLAS_SECRETS_KEY`, tenant id as associated data, ADR 0040), `enabled`, `last_step`. The secret is shown once, at enrolment, and is
  never returned, logged or audited afterwards. Without `ATLAS_SECRETS_KEY` enrolment answers 503, and a user who already has MFA cannot
  use a TOTP code until the key is restored (a recovery code still works; it never falls back to password only).
- **Enrolment is two steps.** `POST /auth/mfa/enrol` stores a pending secret (`enabled = false`) and returns the secret and an
  `otpauth://` URI; `POST /auth/mfa/confirm` with a valid code turns it on and returns the recovery codes once. An unconfirmed
  enrolment has no effect on sign-in. Enrolling again before confirming replaces the pending secret; once enabled, enrolling is a 409.
- **Replay.** `last_step` holds the time step of the last accepted code; a code is accepted only when its step is greater, in one
  guarded `UPDATE ... WHERE last_step < $step` inside the sign-in transaction, so two parallel requests cannot both use one code.
- **Recovery codes.** 10 codes of 64 random bits (`xxxx-xxxx-xxxx-xxxx`), stored only as SHA-256 (they are high entropy, so a fast hash is
  right, as for refresh tokens), single use (`used_at`, consumed with a guarded `UPDATE`). Shown once. They are accepted wherever a
  code is, including disabling.
- **Sign-in.** `POST /auth/login` takes an optional `code`. Password right, MFA on, no code: 401 `mfa_required` (not counted as a failed attempt; the page then
  asks for the code). Wrong, replayed or reused code: 401 `invalid_credentials`, the same as a wrong password. Failures count against the
  same per-account and per-address limits as passwords (5 in 15 minutes, then 429), so guessing six digits is limited to 5 tries per
  window. The MFA check runs before anything is written (a temporary password is not replaced, no session is created) and the
  `auth.login` audit entry says whether a code or a recovery code was used. Refresh does not ask again: a session passed MFA once.
- **Status codes for a wrong code.** At sign-in a wrong code is 401 `invalid_credentials`. At confirm and disable the caller is already signed in, so a wrong code is 422 on the `code` field, not 401: the web client treats a 401 as an ended session and would sign the person out (the same reason `change-password` answers 422 for a wrong current password). Lockout is 429 in both.
- **Recovery codes without the key.** A recovery code is checked by hash, so it signs in even when `ATLAS_SECRETS_KEY` is missing; only a TOTP code needs the key (503 then). Starting enrolment is audited (`auth.mfa_enrol_started`, no secret). A right password without the `new_password` of a temporary-password account is not recorded as a success, so it cannot reset the failure count.
- **Parallel guesses.** The per-account limit is counted before an attempt and recorded after it, so a burst could pass the check together. Every code guess (sign-in, confirm, disable) therefore runs limit check, code check and failure record in one transaction on one owner connection under a per-account advisory lock (`pg_advisory_xact_lock`), so at most 5 wrong codes are ever evaluated per window (`tests/mfa_breaker.rs`, `mfa_disable_breaker.rs`, `mfa_guard.rs`). Waiting for the lock is capped at 3 seconds (`lock_timeout`); past that the request gets a clean 503 so a stuck holder cannot pin the connection pool. The password check, change-password, confirm and disable use the same guard and ONE key, the account's email. Requests for an email first queue inside the process (no pool connection held; at most 3 seconds, then 503), then take one connection and the advisory lock (waiting at most 1 second). The password is checked, and the failure recorded, inside that critical section: nothing is written before the verdict, so a cancelled request leaves no row, a right password never counts as a failure, and parallel right passwords simply take turns. Argon2 runs while the email's lock is held (only that email waits). Change-password uses one connection for the whole call (`tests/login_gate.rs`, `change_password_gate.rs`, `password_burst.rs`).
- **Disable.** `POST /auth/mfa/disable` needs a current code or a recovery code, limited like sign-in (the same subject, the account's email, so sign-in, confirm and disable share one budget of 5 failures per window); it deletes
  the secret and the recovery codes and is audited. Enrol, confirm and disable need the `X-Requested-With` header.
- **Rollout.** A new nullable-by-absence feature: no row means no MFA, so every existing account and every organisation that does not
  enrol behaves exactly as before. No flag, no forced enrolment (an organisation-wide requirement is a follow-up).

## Threat notes and limits

- **Lost device and lost recovery codes lock the person out.** There is no administrator reset in this slice; an operator can delete the
  person's `user_mfa` row. A follow-up should add an audited admin reset.
- **A stolen password plus a phished current code** still works within 30 seconds (TOTP does not stop real-time phishing).
- **Database plus `ATLAS_SECRETS_KEY` exposes secrets**, as for provider keys (0040).
- **Turning MFA on ends the person's other sessions** (all but the one that confirmed, ended with reason `logout_all`, counted in the `auth.mfa_enabled` audit entry): refresh never asks for a code, so a session stolen before enrolment would otherwise stay valid. The current session is found from the refresh cookie; without one, all sessions end.
- Changing a password does not touch MFA; a password reset does not bypass it.
- Session refresh and the demo and sign-up paths never ask for a code (they create accounts without MFA or continue a session that passed).
