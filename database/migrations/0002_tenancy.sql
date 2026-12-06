-- Non-login role the app drops into per request (SET LOCAL ROLE). It owns nothing and is not a
-- superuser, so row-level security applies to it. (RLS is skipped for owners and superusers.)
-- Roles are cluster-wide, so tolerate it already existing (including a concurrent creator).
DO $$ BEGIN
  CREATE ROLE atlas_app NOLOGIN;
EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL;
END $$;
GRANT atlas_app TO CURRENT_USER;

CREATE TABLE tenants (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name       text NOT NULL CHECK (btrim(name) <> ''),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE companies (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  name       text NOT NULL CHECK (btrim(name) <> ''),
  created_at timestamptz NOT NULL DEFAULT now(),
  -- Target for composite FKs (tenant_id, company_id) from tenant-owned tables, so a row can
  -- never point at another tenant's company.
  UNIQUE (tenant_id, id)
);

-- Unset or empty app.tenant_id gives NULL, which matches no row: fail closed.
ALTER TABLE tenants   ENABLE ROW LEVEL SECURITY;
ALTER TABLE companies ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON tenants
  USING (id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON companies
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Tenants are created by an admin/owner connection, not by the app role.
GRANT SELECT ON tenants TO atlas_app;
GRANT SELECT, INSERT, UPDATE ON companies TO atlas_app;
