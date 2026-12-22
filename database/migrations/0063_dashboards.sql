-- Dashboards (ADR 0065): a named, ordered grid of saved-report tiles. Owned by one person, optionally shared with one role.
-- Each person can set one dashboard as their Home dashboard.
CREATE TABLE dashboards (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  owner_id       uuid NOT NULL,
  name           text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 80),
  shared_role_id uuid,
  created_at     timestamptz NOT NULL DEFAULT now(),
  updated_at     timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, owner_id, name),
  FOREIGN KEY (tenant_id, owner_id) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, shared_role_id) REFERENCES roles (tenant_id, id) ON DELETE SET NULL (shared_role_id)
);

CREATE TABLE dashboard_tiles (
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  dashboard_id uuid NOT NULL,
  report_id    uuid NOT NULL,
  position     integer NOT NULL CHECK (position >= 0),
  PRIMARY KEY (tenant_id, dashboard_id, report_id),
  FOREIGN KEY (tenant_id, dashboard_id) REFERENCES dashboards (tenant_id, id) ON DELETE CASCADE,
  FOREIGN KEY (tenant_id, report_id) REFERENCES saved_reports (tenant_id, id) ON DELETE CASCADE
);

CREATE TABLE dashboard_pins (
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  user_id      uuid NOT NULL,
  dashboard_id uuid NOT NULL,
  PRIMARY KEY (tenant_id, user_id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, dashboard_id) REFERENCES dashboards (tenant_id, id) ON DELETE CASCADE
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['dashboards', 'dashboard_tiles', 'dashboard_pins'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, DELETE ON dashboards, dashboard_tiles, dashboard_pins TO atlas_app;
GRANT UPDATE (name, shared_role_id, updated_at) ON dashboards TO atlas_app;
GRANT UPDATE (dashboard_id) ON dashboard_pins TO atlas_app;
