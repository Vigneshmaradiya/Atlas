-- AI stage 0 (ADR 0030): who acted (human, ai or system) on every audit row, per-organisation AI settings, permissions.
-- Additive: existing audit rows become 'human'.
ALTER TABLE audit_logs ADD COLUMN actor_kind text NOT NULL DEFAULT 'human' CHECK (actor_kind IN ('human', 'ai', 'system'));
-- Monthly request counting for the cap reads these rows.
CREATE INDEX audit_logs_ai_usage ON audit_logs (tenant_id, created_at) WHERE actor_kind = 'ai';

-- One row per organisation; no row means AI is off. The API key is never stored: `api_key_env` names an
-- environment variable (ATLAS_AI_KEY_ prefix only, so it cannot name DATABASE_URL and the like) that the server reads.
CREATE TABLE ai_settings (
  tenant_id             uuid PRIMARY KEY REFERENCES tenants (id),
  enabled               boolean NOT NULL DEFAULT false,
  provider              text NOT NULL DEFAULT 'openai_compatible' CHECK (provider IN ('anthropic', 'openai_compatible', 'local')),
  base_url              text CHECK (length(base_url) <= 500),
  model                 text CHECK (length(model) <= 100),
  api_key_env           text CHECK (api_key_env ~ '^ATLAS_AI_KEY_[A-Z0-9_]{1,40}$'),
  monthly_request_cap   integer NOT NULL DEFAULT 1000 CHECK (monthly_request_cap BETWEEN 1 AND 1000000),
  -- Explicit opt-in to a private-network or plain-http endpoint, for a local model (ADR 0030 section 5).
  allow_private_endpoint boolean NOT NULL DEFAULT false,
  updated_by            uuid,
  updated_at            timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE ai_settings ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON ai_settings
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON ai_settings TO atlas_app;

-- Not matched by the '@read' grant, so only admin ('*') holds them until a custom role is given them.
INSERT INTO permissions (code) VALUES ('ai.use'), ('ai.settings') ON CONFLICT DO NOTHING;
SELECT atlas_seed_standard_roles(id) FROM tenants;
