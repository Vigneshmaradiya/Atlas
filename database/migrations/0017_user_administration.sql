-- User administration (ADR 0015): who may manage users, an active flag, a display name, and the
-- standard roles every tenant starts with.

INSERT INTO permissions (code) VALUES ('user.read'), ('user.write'), ('role.read') ON CONFLICT DO NOTHING;

-- Deactivate, never delete: audit entries keep pointing at the user.
ALTER TABLE users ADD COLUMN active boolean NOT NULL DEFAULT true;
ALTER TABLE users ADD COLUMN display_name text CHECK (display_name IS NULL OR btrim(display_name) <> '');

-- One account per email within a provider; the provider enforces the same, this is the second guard.
CREATE UNIQUE INDEX users_email_unique ON users (issuer, lower(email)) WHERE email IS NOT NULL;

-- The app may now create and change users and their role links (RLS still confines it to its tenant).
-- Users are never deleted; role links can be replaced.
GRANT INSERT, UPDATE ON users TO atlas_app;
GRANT INSERT, DELETE ON user_roles TO atlas_app;

-- The standard roles. One function so a new tenant gets the same set as the existing ones.
-- Idempotent: running it again adds only what is missing and never removes a permission.
CREATE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write']),
    ('viewer',      ARRAY['@read'])
  ) AS t(name, grants) LOOP
    INSERT INTO roles (tenant_id, name) VALUES (p_tenant, r.name) ON CONFLICT (tenant_id, name) DO NOTHING;
    SELECT id INTO v_role FROM roles WHERE tenant_id = p_tenant AND name = r.name;
    INSERT INTO role_permissions (tenant_id, role_id, permission_code)
    SELECT p_tenant, v_role, p.code FROM permissions p
    WHERE '*' = ANY (r.grants)
       OR p.code = ANY (r.grants)
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;

-- Existing tenants get the standard roles now.
SELECT atlas_seed_standard_roles(id) FROM tenants;
