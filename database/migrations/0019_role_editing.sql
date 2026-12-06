-- Custom roles (ADR 0015 amendment). The five standard roles stay read-only: a migration may re-seed them, so a
-- permission removed from an edited "buyer" would quietly return. Organisations customise by duplicating one.
ALTER TABLE roles ADD COLUMN standard boolean NOT NULL DEFAULT false;
UPDATE roles SET standard = true WHERE name IN ('admin', 'buyer', 'approver', 'storekeeper', 'viewer');

INSERT INTO permissions (code) VALUES ('role.write') ON CONFLICT DO NOTHING;

GRANT INSERT, UPDATE, DELETE ON roles TO atlas_app;
GRANT INSERT, DELETE ON role_permissions TO atlas_app;

-- Same seed as before, except it only ever writes to the role it created as standard, never to a custom role that
-- happens to share a name.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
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
    INSERT INTO roles (tenant_id, name, standard) VALUES (p_tenant, r.name, true) ON CONFLICT (tenant_id, name) DO NOTHING;
    SELECT id INTO v_role FROM roles WHERE tenant_id = p_tenant AND name = r.name AND standard;
    CONTINUE WHEN v_role IS NULL;
    INSERT INTO role_permissions (tenant_id, role_id, permission_code)
    SELECT p_tenant, v_role, p.code FROM permissions p
    WHERE '*' = ANY (r.grants)
       OR p.code = ANY (r.grants)
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;

-- The administrator role gets role.write now.
SELECT atlas_seed_standard_roles(id) FROM tenants;
