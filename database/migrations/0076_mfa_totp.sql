-- TOTP second factor (ADR 0047). One row per user; no row means no MFA. Tenant tables: RLS and composite foreign keys.

CREATE TABLE user_mfa (
  tenant_id     uuid NOT NULL,
  user_id       uuid NOT NULL PRIMARY KEY,
  -- the base32 secret sealed by the server key (Vault, ADR 0040); never returned after enrolment
  secret_sealed text NOT NULL CHECK (secret_sealed LIKE 'v1:%'),
  -- false until the person proves the app works with a first code
  enabled       boolean NOT NULL DEFAULT false,
  -- the time step of the last accepted code: a code is accepted only for a greater step (no replay)
  last_step     bigint NOT NULL DEFAULT 0,
  created_at    timestamptz NOT NULL DEFAULT now(),
  confirmed_at  timestamptz,
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id)
);
ALTER TABLE user_mfa ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON user_mfa
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON user_mfa TO atlas_app;

-- Single-use recovery codes. Only the SHA-256 is stored.
CREATE TABLE user_mfa_recovery (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL,
  user_id    uuid NOT NULL,
  code_hash  text NOT NULL,
  used_at    timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (user_id, code_hash),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id)
);
ALTER TABLE user_mfa_recovery ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON user_mfa_recovery
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE, DELETE ON user_mfa_recovery TO atlas_app;
