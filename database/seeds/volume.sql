-- DEV ONLY. Adds realistic volume for the tenant Acme so screens are judged with thousands of rows, not two:
-- 400 suppliers, 3,000 purchase orders with two lines each, in every status. Safe to run once after seed-dev.sql.
-- Numbers start at PO-100001 so they never collide with orders made in the app.
DO $$
DECLARE t uuid; c uuid; w uuid; u1 uuid; u2 uuid; p1 uuid; p2 uuid; um1 uuid; um2 uuid;
BEGIN
  SELECT id INTO t FROM tenants WHERE id = 'aaaaaaaa-0000-0000-0000-000000000001';
  SELECT id INTO c FROM companies WHERE tenant_id = t LIMIT 1;
  SELECT id INTO w FROM warehouses WHERE tenant_id = t LIMIT 1;
  SELECT id INTO u1 FROM users WHERE tenant_id = t ORDER BY created_at LIMIT 1;
  SELECT id INTO u2 FROM users WHERE tenant_id = t AND id <> u1 ORDER BY created_at LIMIT 1;
  SELECT id, uom_id INTO p1, um1 FROM products WHERE tenant_id = t ORDER BY created_at LIMIT 1;
  SELECT id, uom_id INTO p2, um2 FROM products WHERE tenant_id = t ORDER BY created_at OFFSET 1 LIMIT 1;
  IF t IS NULL OR c IS NULL OR w IS NULL OR u2 IS NULL OR p2 IS NULL THEN RAISE EXCEPTION 'run seed-dev.sql and the API migrations first'; END IF;

  INSERT INTO suppliers (tenant_id, code, name, email, active)
  SELECT t, 'V' || lpad(i::text, 4, '0'),
         (ARRAY['Northwind','Harbor','Summit','Cedar','Ironbridge','Lakeside','Meridian','Redwood','Atlas Tool','Granite'])[1 + i % 10] || ' ' ||
         (ARRAY['Fasteners','Steel','Logistics','Plastics','Electricals','Packaging','Tools','Bearings'])[1 + (i / 10) % 8] || ' ' || i,
         'sales' || i || '@supplier.example', i % 17 <> 0
  FROM generate_series(1, 400) i ON CONFLICT DO NOTHING;

  INSERT INTO purchase_orders (tenant_id, number, status, company_id, supplier_id, warehouse_id, currency, order_date, notes, created_by, created_at, updated_at)
  SELECT t, 'PO-' || lpad((100000 + i)::text, 6, '0'), 'draft', c,
         (SELECT id FROM suppliers WHERE tenant_id = t ORDER BY code OFFSET (i * 7) % 400 LIMIT 1), w, 'INR',
         CURRENT_DATE - (i % 240), CASE WHEN i % 9 = 0 THEN 'Rush order, confirm delivery date' END, u1,
         now() - (i || ' hours')::interval, now() - (i || ' hours')::interval
  FROM generate_series(1, 3000) i ON CONFLICT DO NOTHING;

  INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, tax_rate, uom_id, uom_factor, base_quantity)
  SELECT t, o.id, 1, p1, 1 + (n % 40), 10 + (n % 90), 18, um1, 1, 1 + (n % 40)
  FROM (SELECT id, row_number() OVER (ORDER BY number) n FROM purchase_orders WHERE tenant_id = t AND number >= 'PO-100001') o
  ON CONFLICT DO NOTHING;
  INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, tax_rate, uom_id, uom_factor, base_quantity)
  SELECT t, o.id, 2, p2, 1 + (n % 25), 2 + (n % 30), 0, um2, 1, 1 + (n % 25)
  FROM (SELECT id, row_number() OVER (ORDER BY number) n FROM purchase_orders WHERE tenant_id = t AND number >= 'PO-100001') o
  ON CONFLICT DO NOTHING;

  -- Spread the statuses by walking each order through the legal transitions (the database enforces them; lines freeze once approved).
  CREATE TEMP TABLE vol ON COMMIT DROP AS
    SELECT id, (row_number() OVER (ORDER BY number))::int % 8 g FROM purchase_orders WHERE tenant_id = t AND number >= 'PO-100001';
  UPDATE purchase_orders o SET status = 'approved', approved_by = u2, approved_at = o.created_at + interval '2 hours' FROM vol WHERE o.id = vol.id AND vol.g IN (2, 3, 4, 5, 6);
  UPDATE purchase_orders o SET status = 'partially_received' FROM vol WHERE o.id = vol.id AND vol.g IN (4, 5, 6);
  UPDATE purchase_orders o SET status = 'received' FROM vol WHERE o.id = vol.id AND vol.g IN (5, 6);
  UPDATE purchase_orders o SET status = 'cancelled' FROM vol WHERE o.id = vol.id AND vol.g = 7;
END $$;
