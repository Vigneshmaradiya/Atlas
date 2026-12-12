-- Dev data: two tenants, one user each. dev-native.sql then gives the users their sign-in address and passwords.
-- Idempotent. Dev only: never run against a real database.
INSERT INTO tenants (id, name) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'Acme'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'Globex') ON CONFLICT DO NOTHING;
INSERT INTO companies (id, tenant_id, name) VALUES
  ('aaaaaaaa-1111-0000-0000-000000000001', 'aaaaaaaa-0000-0000-0000-000000000001', 'Acme Manufacturing Pvt Ltd'),
  ('bbbbbbbb-1111-0000-0000-000000000002', 'bbbbbbbb-0000-0000-0000-000000000002', 'Globex Distribution Pvt Ltd') ON CONFLICT DO NOTHING;
INSERT INTO users (id, tenant_id, issuer, subject, email) VALUES
  ('aaaaaaaa-2222-0000-0000-000000000001', 'aaaaaaaa-0000-0000-0000-000000000001', 'http://localhost:8080/realms/atlas', 'bb4f95c5-2aba-4131-a9dd-fa1e890656a3', 'alice@acme.test'),
  ('bbbbbbbb-2222-0000-0000-000000000002', 'bbbbbbbb-0000-0000-0000-000000000002', 'http://localhost:8080/realms/atlas', '186647bc-7a72-49fe-9a56-601356292853', 'bob@globex.test') ON CONFLICT DO NOTHING;
INSERT INTO roles (id, tenant_id, name, standard) VALUES
  ('aaaaaaaa-3333-0000-0000-000000000001', 'aaaaaaaa-0000-0000-0000-000000000001', 'admin', true),
  ('bbbbbbbb-3333-0000-0000-000000000002', 'bbbbbbbb-0000-0000-0000-000000000002', 'viewer', true) ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-3333-0000-0000-000000000001', 'company.read'),
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-3333-0000-0000-000000000001', 'company.write'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'bbbbbbbb-3333-0000-0000-000000000002', 'company.read') ON CONFLICT DO NOTHING;
INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-2222-0000-0000-000000000001', 'aaaaaaaa-3333-0000-0000-000000000001'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'bbbbbbbb-2222-0000-0000-000000000002', 'bbbbbbbb-3333-0000-0000-000000000002') ON CONFLICT DO NOTHING;

-- Master data permissions and units (added with migration 0007).
INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-3333-0000-0000-000000000001', 'product.read'),
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-3333-0000-0000-000000000001', 'product.write'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'bbbbbbbb-3333-0000-0000-000000000002', 'product.read') ON CONFLICT DO NOTHING;
INSERT INTO units_of_measure (tenant_id, code, name)
SELECT t.id, u.code, u.name FROM tenants t,
  (VALUES ('PCS', 'Pieces'), ('KG', 'Kilogram'), ('M', 'Metre')) AS u(code, name)
ON CONFLICT DO NOTHING;

-- Suppliers and warehouses (migration 0008).
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, p.code FROM roles r, permissions p
WHERE r.name = 'admin' AND p.code IN ('supplier.read', 'supplier.write', 'warehouse.read', 'warehouse.write')
ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, p.code FROM roles r, permissions p
WHERE r.name = 'viewer' AND p.code IN ('supplier.read', 'warehouse.read')
ON CONFLICT DO NOTHING;
INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-1111-0000-0000-000000000001', 'MAIN', 'Main warehouse'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'bbbbbbbb-1111-0000-0000-000000000002', 'MAIN', 'Main warehouse') ON CONFLICT DO NOTHING;
INSERT INTO suppliers (tenant_id, code, name, email) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'STEELCO', 'Steel Co', 'sales@steelco.test'),
  ('bbbbbbbb-0000-0000-0000-000000000002', 'FASTENERS', 'Fasteners Ltd', 'orders@fasteners.test') ON CONFLICT DO NOTHING;

-- Purchase orders (migration 0009): admin reads/writes/approves, viewer only reads.
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, p.code FROM roles r, permissions p
WHERE r.name = 'admin' AND p.code IN ('purchase_order.read', 'purchase_order.write', 'purchase_order.approve')
ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, 'purchase_order.read' FROM roles r WHERE r.name = 'viewer'
ON CONFLICT DO NOTHING;

-- Carol: a second Acme admin, so one person can create an order and another approve it.
INSERT INTO users (id, tenant_id, issuer, subject, email) VALUES
  ('aaaaaaaa-2222-0000-0000-000000000003', 'aaaaaaaa-0000-0000-0000-000000000001', 'http://localhost:8080/realms/atlas', '1d99a1d2-a6d5-4bed-9c1c-82f320ede333', 'carol@acme.test') ON CONFLICT (id) DO UPDATE SET subject = EXCLUDED.subject;
INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES
  ('aaaaaaaa-0000-0000-0000-000000000001', 'aaaaaaaa-2222-0000-0000-000000000003', 'aaaaaaaa-3333-0000-0000-000000000001') ON CONFLICT DO NOTHING;

-- Goods receipts and stock (migration 0011): admins receive and read stock, viewers read stock.
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, p.code FROM roles r, permissions p
WHERE r.name = 'admin' AND p.code IN ('goods_receipt.write', 'stock.read')
ON CONFLICT DO NOTHING;
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, 'stock.read' FROM roles r WHERE r.name = 'viewer'
ON CONFLICT DO NOTHING;

-- Two Acme products (counted in KG) so the end-to-end tests have something to order on a fresh database.
INSERT INTO products (tenant_id, sku, name, uom_id)
SELECT u.tenant_id, p.sku, p.name, u.id
FROM units_of_measure u, (VALUES ('NUT-M8', 'M8 nut'), ('WASHER-8', 'M8 washer')) AS p(sku, name)
WHERE u.code = 'KG' AND u.tenant_id = 'aaaaaaaa-0000-0000-0000-000000000001'
ON CONFLICT DO NOTHING;

-- Reversing goods receipts (migration 0012): admins only.
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, 'goods_receipt.reverse' FROM roles r WHERE r.name = 'admin'
ON CONFLICT DO NOTHING;

-- Reorder levels (migration 0016): admins set them; viewers read stock (and so the low-stock list).
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT r.tenant_id, r.id, 'reorder_level.write' FROM roles r WHERE r.name = 'admin'
ON CONFLICT DO NOTHING;

-- Display names (migration 0017) for the dev users; real users get theirs when an administrator adds them.
UPDATE users SET display_name = CASE email
  WHEN 'alice@acme.test' THEN 'Alice Acme' WHEN 'carol@acme.test' THEN 'Carol Acme' WHEN 'bob@globex.test' THEN 'Bob Globex' END
WHERE email IN ('alice@acme.test', 'carol@acme.test', 'bob@globex.test') AND display_name IS NULL;

-- Standard roles and their permissions (migration 0017), including the user administration permissions for the
-- hand-written admin and viewer roles above. Idempotent.
SELECT atlas_seed_standard_roles(id) FROM tenants;
