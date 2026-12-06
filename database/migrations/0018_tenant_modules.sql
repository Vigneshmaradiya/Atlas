-- Which business modules an organisation has switched off (ADR 0016). A missing row means the module is on, so
-- tenants created later, and modules added later, start enabled without any seeding step.
CREATE TABLE tenant_modules (
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  module_id  text NOT NULL,
  enabled    boolean NOT NULL,
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, module_id)
);
ALTER TABLE tenant_modules ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenant_modules
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT, UPDATE ON tenant_modules TO atlas_app;

-- Who may switch modules. The administrator role holds every permission, so existing tenants get it from re-seeding.
INSERT INTO permissions (code) VALUES ('module.write') ON CONFLICT DO NOTHING;
SELECT atlas_seed_standard_roles(id) FROM tenants;
