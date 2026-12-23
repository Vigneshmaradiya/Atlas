-- LOAD TEST ONLY: fills a scratch database to a named size. Run after seed-dev.sql and seed-dev-native
-- (tenant Acme), as the database owner:  psql -v scale=1 -v issuer=http://localhost:5173 -f loadtest.sql
-- scale 1 = "small": 10,000 purchase order lines, 50,000 stock movements, 20,000 journal lines. 10 = medium, 100 = large.
-- It TOPS UP to the target (rows tagged LT / lt are counted), so small -> medium -> large can be run in turn.
-- Everything it makes lives in its OWN company ("Zz Load test ...", named to sort last), with codes LT-/LTV/LTC/PO-9, so a database that
-- also holds real or demo data is never mixed up with it. Never run it against such a database anyway; to remove load-test data from a
-- throwaway database, drop the database (ledgers are append-only, there is no delete): see tools/loadtest/README.md, "Purging".
-- It switches triggers off for the session (replica role) to bulk-load fast; the data it writes is valid by construction.
\set ON_ERROR_STOP on
SET session_replication_role = replica;
SET synchronous_commit = off;
SELECT 'aaaaaaaa-0000-0000-0000-000000000001'::uuid AS t, 'aaaaaaaa-1111-0000-0000-0000000000f1'::uuid AS c \gset
BEGIN;
INSERT INTO companies (id, tenant_id, name) VALUES (:'c', :'t', 'Zz Load test company (throwaway, see tools/loadtest/README.md)') ON CONFLICT DO NOTHING;
-- Master data (fixed size): 450 users, 200 products, 5 warehouses, 400 suppliers, 300 customers, 10 accounts, one period.
INSERT INTO users (tenant_id, issuer, subject, email, display_name, email_verified_at)
SELECT :'t', :'issuer', 'lt-user-' || i, 'lt' || lpad(i::text, 4, '0') || '@acme.test', 'Load user ' || i, now()
FROM generate_series(1, 450) i ON CONFLICT DO NOTHING;
INSERT INTO user_roles (tenant_id, user_id, role_id)
SELECT :'t', u.id, 'aaaaaaaa-3333-0000-0000-000000000001' FROM users u WHERE u.tenant_id = :'t' AND u.email LIKE 'lt%@acme.test'
ON CONFLICT DO NOTHING;
INSERT INTO user_credentials (tenant_id, user_id, password_hash)
SELECT :'t', u.id, (SELECT password_hash FROM user_credentials c JOIN users a ON a.id = c.user_id WHERE a.email = 'alice@acme.test') -- alice-dev
FROM users u WHERE u.tenant_id = :'t' AND u.email LIKE 'lt%@acme.test' ON CONFLICT DO NOTHING;
INSERT INTO products (tenant_id, sku, name, uom_id)
SELECT :'t', 'LT-' || lpad(i::text, 4, '0'), (ARRAY['Hex bolt','Nut','Washer','Bearing','Gasket','Bracket','Cable','Valve'])[1 + i % 8] || ' type ' || i,
       (SELECT id FROM units_of_measure WHERE tenant_id = :'t' AND code = 'KG')
FROM generate_series(1, 200) i ON CONFLICT DO NOTHING;
INSERT INTO warehouses (tenant_id, company_id, code, name)
SELECT :'t', :'c', 'LT' || i, 'Load warehouse ' || i FROM generate_series(1, 4) i ON CONFLICT DO NOTHING;
INSERT INTO suppliers (tenant_id, code, name, email, active)
SELECT :'t', 'LTV' || lpad(i::text, 4, '0'),
  (ARRAY['Northwind','Harbor','Summit','Cedar','Ironbridge','Lakeside','Meridian','Redwood'])[1 + i % 8] || ' Supply ' || i, 'v' || i || '@supplier.example', true
FROM generate_series(1, 400) i ON CONFLICT DO NOTHING;
INSERT INTO customers (tenant_id, code, name, email)
SELECT :'t', 'LTC' || lpad(i::text, 4, '0'), (ARRAY['Orion','Vega','Polar','Delta','Nimbus'])[1 + i % 5] || ' Retail ' || i, 'c' || i || '@customer.example'
FROM generate_series(1, 300) i ON CONFLICT DO NOTHING;
INSERT INTO accounts (tenant_id, company_id, code, name, account_type, postable)
SELECT :'t', :'c', 'LT' || (1000 + i), 'Load account ' || i, (ARRAY['asset','liability','equity','income','expense'])[1 + i % 5], true
FROM generate_series(1, 10) i ON CONFLICT DO NOTHING;
INSERT INTO fiscal_periods (tenant_id, company_id, name, start_date, end_date)
VALUES (:'t', :'c', 'LT-PERIOD', current_date - 800, current_date + 400) ON CONFLICT DO NOTHING;
COMMIT;

-- Purchase orders: 3 lines each, so scale*10000 lines = scale*3334 orders. Statuses 25% draft, 20% approved, 15% partial, 30% received, 10% cancelled.
BEGIN;
SELECT count(*) AS have FROM purchase_orders WHERE tenant_id = :'t' AND number LIKE 'PO-9%' \gset
SELECT (:scale * 10000 / 3 + 1)::int AS want \gset
CREATE TEMP TABLE np AS SELECT gen_random_uuid() id, i FROM generate_series(:have + 1, GREATEST(:want, :have)) i;
INSERT INTO purchase_orders (id, tenant_id, number, status, company_id, supplier_id, warehouse_id, currency, order_date, created_by, approved_by, approved_at, created_at, updated_at)
SELECT n.id, :'t', 'PO-9' || lpad(n.i::text, 6, '0'), s.status, :'c',
  (SELECT id FROM suppliers WHERE tenant_id = :'t' AND code = 'LTV' || lpad((1 + (n.i * 7) % 400)::text, 4, '0')),
  (SELECT id FROM warehouses WHERE tenant_id = :'t' AND code = 'LT' || (1 + n.i % 4)), 'INR', current_date - (n.i * 13 % 540)::int,
  (SELECT id FROM users WHERE tenant_id = :'t' AND email = 'lt' || lpad((1 + n.i % 449)::text, 4, '0') || '@acme.test'),
  CASE WHEN s.status <> 'draft' AND s.status <> 'cancelled' THEN (SELECT id FROM users WHERE tenant_id = :'t' AND email = 'lt' || lpad((2 + n.i % 449)::text, 4, '0') || '@acme.test') END,
  CASE WHEN s.status <> 'draft' AND s.status <> 'cancelled' THEN now() - ((n.i * 13 % 540) || ' days')::interval END,
  now() - ((n.i * 13 % 540) || ' days')::interval, now() - ((n.i * 13 % 540) || ' days')::interval
FROM np n CROSS JOIN LATERAL (SELECT (ARRAY['draft','draft','draft','draft','approved','approved','approved','approved','partially_received','partially_received','partially_received',
  'received','received','received','received','received','received','cancelled','cancelled','cancelled'])[1 + n.i % 20] AS status) s;
INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, tax_rate, uom_id, uom_factor, base_quantity, tax_amount, received_quantity)
SELECT :'t', o.id, l.k, p.id, q.qty, 5 + (n.i * l.k) % 95, 18, p.uom_id, 1, q.qty, round(q.qty * (5 + (n.i * l.k) % 95) * 0.18, 2),
  CASE o.status WHEN 'received' THEN q.qty WHEN 'partially_received' THEN floor(q.qty / 2) ELSE 0 END
FROM np n JOIN purchase_orders o ON o.id = n.id CROSS JOIN generate_series(1, 3) l(k)
CROSS JOIN LATERAL (SELECT 1 + (n.i * l.k) % 40 AS qty) q
JOIN products p ON p.tenant_id = :'t' AND p.sku = 'LT-' || lpad((1 + (n.i * 31 + l.k * 17) % 200)::text, 4, '0');
COMMIT;

-- Stock movements: scale*50000, skewed to a few hot products, 4 warehouses, spread over 540 days; stock_balances is the sum.
BEGIN;
SELECT count(*) AS have FROM stock_movements WHERE tenant_id = :'t' AND source_type = 'loadtest' \gset
SELECT (:scale * 50000) AS want \gset
INSERT INTO stock_movements (tenant_id, product_id, warehouse_id, quantity, movement_type, source_type, source_id, created_by, created_at, company_id)
SELECT :'t', p.id, w.id, CASE WHEN g.i % 5 = 0 THEN -(1 + g.i % 20) ELSE 1 + g.i % 50 END, CASE WHEN g.i % 5 = 0 THEN 'adjustment' ELSE 'receipt' END,
  'loadtest', gen_random_uuid(), (SELECT id FROM users WHERE tenant_id = :'t' AND email = 'lt0001@acme.test'),
  now() - make_interval(secs => g.d * 86400), :'c'
FROM (SELECT i, 1 + floor(200 * power(random(), 2))::int AS pn, random() * 540 AS d FROM generate_series(:have + 1, GREATEST(:want, :have)) i OFFSET 0) g
JOIN products p ON p.tenant_id = :'t' AND p.sku = 'LT-' || lpad(g.pn::text, 4, '0')
JOIN warehouses w ON w.tenant_id = :'t' AND w.code = 'LT' || (1 + g.i % 4);
-- Only positive running totals are allowed in a balance: rebuild the projection from receipts less issues, floored at 0 (the load test reads, it does not audit it).
DELETE FROM stock_balances WHERE tenant_id = :'t' AND product_id IN (SELECT id FROM products WHERE sku LIKE 'LT-%');
INSERT INTO stock_balances (tenant_id, product_id, warehouse_id, quantity, company_id)
SELECT :'t', product_id, warehouse_id, GREATEST(sum(quantity), 0), :'c' FROM stock_movements
WHERE tenant_id = :'t' AND source_type = 'loadtest' GROUP BY product_id, warehouse_id;
COMMIT;

-- Journal: scale*10000 entries of two lines (scale*10000 lines), posted, over 540 days.
BEGIN;
SELECT count(*) AS have FROM journal_entries WHERE tenant_id = :'t' AND number LIKE 'LT-JE-%' \gset
SELECT (:scale * 10000) AS want \gset
CREATE TEMP TABLE nj AS SELECT gen_random_uuid() id, i FROM generate_series(:have + 1, GREATEST(:want, :have)) i;
INSERT INTO journal_entries (id, tenant_id, company_id, number, status, entry_date, currency, memo, period_id, created_by, posted_by, posted_at, created_at)
SELECT n.id, :'t', :'c', 'LT-JE-' || lpad(n.i::text, 8, '0'), 'posted', current_date - (n.i * 7 % 540)::int, 'INR', 'Load test entry ' || n.i,
  (SELECT id FROM fiscal_periods WHERE tenant_id = :'t' AND name = 'LT-PERIOD'),
  (SELECT id FROM users WHERE tenant_id = :'t' AND email = 'lt0001@acme.test'), (SELECT id FROM users WHERE tenant_id = :'t' AND email = 'lt0002@acme.test'),
  now() - ((n.i * 7 % 540) || ' days')::interval, now() - ((n.i * 7 % 540) || ' days')::interval
FROM nj n;
INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit)
SELECT :'t', n.id, l.k, a.id, CASE WHEN l.k = 1 THEN amt.v ELSE 0 END, CASE WHEN l.k = 2 THEN amt.v ELSE 0 END
FROM nj n CROSS JOIN generate_series(1, 2) l(k) CROSS JOIN LATERAL (SELECT 10 + (n.i * 37) % 9990 AS v) amt
JOIN accounts a ON a.tenant_id = :'t' AND a.code = 'LT' || (1001 + (n.i + l.k * 3) % 10);
COMMIT;
RESET session_replication_role;
ANALYZE;
