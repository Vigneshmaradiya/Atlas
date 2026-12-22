-- Company glossary (ADR 0066): a versioned markdown document of definitions. Append-only: each save is a new version.
CREATE TABLE glossary_versions (
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  version    integer NOT NULL CHECK (version >= 1),
  body       text NOT NULL CHECK (char_length(body) <= 20000),
  note       text CHECK (note IS NULL OR char_length(note) <= 200),
  created_by uuid NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, version),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE glossary_versions ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON glossary_versions
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON glossary_versions TO atlas_app;

INSERT INTO permissions (code) VALUES ('glossary.read'), ('glossary.write') ON CONFLICT DO NOTHING;
-- Standard roles: admin gets both (*), every role with @read gets glossary.read.
SELECT atlas_seed_standard_roles(id) FROM tenants;
