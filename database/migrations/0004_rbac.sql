-- Global catalogue of permission codes (not tenant data).
CREATE TABLE permissions (code text PRIMARY KEY CHECK (code ~ '^[a-z_]+\.[a-z_]+$'));
INSERT INTO permissions (code) VALUES ('company.read'), ('company.write');

CREATE TABLE roles (
  id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id uuid NOT NULL REFERENCES tenants (id),
  name      text NOT NULL CHECK (btrim(name) <> ''),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, name)
);

-- Composite FKs (tenant_id, x_id) make a cross-tenant link impossible, whatever the app does.
CREATE TABLE role_permissions (
  tenant_id       uuid NOT NULL,
  role_id         uuid NOT NULL,
  permission_code text NOT NULL REFERENCES permissions (code),
  PRIMARY KEY (role_id, permission_code),
  FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id)
);

CREATE TABLE user_roles (
  tenant_id uuid NOT NULL,
  user_id   uuid NOT NULL,
  role_id   uuid NOT NULL,
  PRIMARY KEY (user_id, role_id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, role_id) REFERENCES roles (tenant_id, id)
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['roles', 'role_permissions', 'user_roles'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT ON %I TO atlas_app', t);
  END LOOP;
END $$;
GRANT SELECT ON permissions TO atlas_app;
