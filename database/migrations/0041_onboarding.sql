-- First-run setup (ADR 0037): the record that an organisation has been set up, and invitations to join it.

CREATE TABLE tenant_setup (
  tenant_id                 uuid PRIMARY KEY REFERENCES tenants (id),
  organisation_name         text NOT NULL CHECK (btrim(organisation_name) <> '' AND length(organisation_name) <= 200),
  company_id                uuid NOT NULL,
  country                   text NOT NULL CHECK (country ~ '^[A-Z]{2}$'),
  currency                  text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  fiscal_year_start_month   smallint NOT NULL CHECK (fiscal_year_start_month BETWEEN 1 AND 12),
  industry_pack             text NOT NULL,
  pack_version              integer NOT NULL,
  applied_by                uuid NOT NULL,
  applied_at                timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, applied_by) REFERENCES users (tenant_id, id)
);

-- Only a hash of the token is stored: a database leak does not leak working invitation links.
CREATE TABLE invitations (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  email       text NOT NULL CHECK (email = lower(btrim(email)) AND length(email) <= 254),
  role_id     uuid NOT NULL,
  token_hash  text NOT NULL UNIQUE,
  expires_at  timestamptz NOT NULL,
  created_by  uuid NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  accepted_at timestamptz,
  revoked_at  timestamptz,
  user_id     uuid,
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id)
);
-- One open invitation per email and organisation; resend replaces the token instead of adding a row.
CREATE UNIQUE INDEX invitations_one_open ON invitations (tenant_id, email) WHERE accepted_at IS NULL AND revoked_at IS NULL;

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['tenant_setup', 'invitations'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO atlas_app', t);
  END LOOP;
END $$;
GRANT UPDATE (token_hash, expires_at, accepted_at, revoked_at, user_id) ON invitations TO atlas_app;

INSERT INTO permissions (code) VALUES ('setup.run'), ('invitation.write') ON CONFLICT DO NOTHING;

-- The seed function is unchanged since 0040 (the admin role is '*'), so re-running it gives every admin the new codes.
SELECT atlas_seed_standard_roles(id) FROM tenants;
