-- Dev data, step 2 for native sign-in (ADR 0046): run after dev.sql, with `psql -v issuer=http://localhost:5173` (the
-- ATLAS_PUBLIC_URL the API runs with). It moves alice, bob and carol from Keycloak to Atlas's own sign-in and gives them the
-- same dev passwords Keycloak had: alice-dev, bob-dev, carol-dev (shorter than the 10-character rule: seeds bypass it).
-- Idempotent. Dev only: never run against a real database. The hashes are argon2id; a unit test checks they still verify.
UPDATE users SET issuer = :'issuer' WHERE email IN ('alice@acme.test', 'bob@globex.test', 'carol@acme.test');
INSERT INTO user_credentials (tenant_id, user_id, password_hash)
SELECT u.tenant_id, u.id, v.hash FROM users u JOIN (VALUES
  ('$argon2id$v=19$m=19456,t=2,p=1$et+cxwZnIoQ+0jONuwijlg$PhZsvuB2u7WxP9sBb3vFTBS+BKxaoVm+QzB72X7YvHU', 'alice@acme.test'), -- alice-dev
  ('$argon2id$v=19$m=19456,t=2,p=1$GJC6+F7jeUbzWeuQpsfdCw$nx7dHtEROywVt3jitBowGzxQDpYnlCLkTbXjzKUOl7o', 'bob@globex.test'), -- bob-dev
  ('$argon2id$v=19$m=19456,t=2,p=1$afKm0PH2gMF3p2i7zPtGRw$oihFCpzolE6+dOvMsBX3xSy10xjuaZs7j/HVM1ObYOo', 'carol@acme.test') -- carol-dev
) AS v(hash, email) ON u.email = v.email
ON CONFLICT (user_id) DO UPDATE SET password_hash = EXCLUDED.password_hash, must_change = false, updated_at = now();
