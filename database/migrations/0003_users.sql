CREATE TABLE users (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  issuer     text NOT NULL CHECK (btrim(issuer) <> ''),
  subject    text NOT NULL CHECK (btrim(subject) <> ''),
  email      text,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (issuer, subject),
  UNIQUE (tenant_id, id)
);

-- Same tenant policy as other tenant tables. The pre-tenant login lookup uses the owner
-- connection (see atlas_identity::find_user), which RLS does not apply to.
ALTER TABLE users ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON users
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT ON users TO atlas_app;
