-- Sales foundation (ADR 0032): customers, quotations, sales orders, deliveries. No pricing rules, tax, invoicing or GL posting.
INSERT INTO permissions (code) VALUES
  ('customer.read'), ('customer.write'),
  ('quotation.read'), ('quotation.write'),
  ('sales_order.read'), ('sales_order.write'), ('sales_order.confirm'), ('sales_order.credit_override'),
  ('delivery.read'), ('delivery.write'), ('delivery.reverse')
ON CONFLICT DO NOTHING;

CREATE TABLE customers (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  code               text NOT NULL CHECK (code ~ '^[A-Z0-9][A-Z0-9._-]{0,19}$'),
  name               text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 200),
  email              text CHECK (length(email) <= 254),
  phone              text CHECK (length(phone) <= 30),
  payment_terms_days integer NOT NULL DEFAULT 0 CHECK (payment_terms_days BETWEEN 0 AND 365),
  -- NULL means no limit; 0 means no credit. One currency is assumed: the check compares orders in the same currency only.
  credit_limit       numeric(18, 2) CHECK (credit_limit >= 0),
  active             boolean NOT NULL DEFAULT true,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, code),
  UNIQUE (tenant_id, id)
);

CREATE TABLE quotations (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  number      text NOT NULL,
  status      text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'sent', 'accepted', 'rejected', 'expired')),
  company_id  uuid NOT NULL,
  customer_id uuid NOT NULL,
  warehouse_id uuid NOT NULL,
  currency    text NOT NULL DEFAULT 'INR' CHECK (currency ~ '^[A-Z]{3}$'),
  quote_date  date NOT NULL DEFAULT current_date,
  valid_until date,
  notes       text CHECK (length(notes) <= 1000),
  created_by  uuid NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, number),
  CHECK (valid_until IS NULL OR valid_until >= quote_date),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX quotations_status ON quotations (tenant_id, status, created_at DESC);

CREATE TABLE quotation_lines (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  quotation_id uuid NOT NULL,
  line_no      integer NOT NULL CHECK (line_no > 0),
  product_id   uuid NOT NULL,
  quantity     numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price   numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  line_total   numeric(18, 2) GENERATED ALWAYS AS (round(quantity * unit_price, 2)) STORED,
  UNIQUE (quotation_id, line_no),
  UNIQUE (quotation_id, product_id),
  FOREIGN KEY (tenant_id, quotation_id) REFERENCES quotations (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

CREATE TABLE sales_orders (
  id                     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id              uuid NOT NULL REFERENCES tenants (id),
  number                 text NOT NULL,
  status                 text NOT NULL DEFAULT 'draft'
                         CHECK (status IN ('draft', 'confirmed', 'partially_delivered', 'delivered', 'cancelled')),
  company_id             uuid NOT NULL,
  customer_id            uuid NOT NULL,
  warehouse_id           uuid NOT NULL,
  quotation_id           uuid,
  currency               text NOT NULL DEFAULT 'INR' CHECK (currency ~ '^[A-Z]{3}$'),
  order_date             date NOT NULL DEFAULT current_date,
  delivery_date          date,
  notes                  text CHECK (length(notes) <= 1000),
  -- Set the stock aside for this order when it is confirmed.
  reserve_stock          boolean NOT NULL DEFAULT false,
  created_by             uuid NOT NULL,
  confirmed_by           uuid,
  confirmed_at           timestamptz,
  credit_override_reason text CHECK (length(credit_override_reason) <= 500),
  created_at             timestamptz NOT NULL DEFAULT now(),
  updated_at             timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, number),
  -- One order per quotation.
  UNIQUE (tenant_id, quotation_id),
  CHECK (status IN ('draft', 'cancelled') OR confirmed_by IS NOT NULL),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, quotation_id) REFERENCES quotations (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, confirmed_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX sales_orders_status ON sales_orders (tenant_id, status, created_at DESC);
CREATE INDEX sales_orders_customer ON sales_orders (tenant_id, customer_id, status);

CREATE TABLE sales_order_lines (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  sales_order_id     uuid NOT NULL,
  line_no            integer NOT NULL CHECK (line_no > 0),
  product_id         uuid NOT NULL,
  quantity           numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price         numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  line_total         numeric(18, 2) GENERATED ALWAYS AS (round(quantity * unit_price, 2)) STORED,
  -- Moved by deliveries; the CHECK is the database's own over-delivery guard.
  delivered_quantity numeric(18, 4) NOT NULL DEFAULT 0 CHECK (delivered_quantity >= 0 AND delivered_quantity <= quantity),
  -- The active reservation holding this line's undelivered stock, if any.
  reservation_id     uuid,
  UNIQUE (tenant_id, id),
  UNIQUE (sales_order_id, line_no),
  UNIQUE (sales_order_id, product_id),
  FOREIGN KEY (tenant_id, sales_order_id) REFERENCES sales_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id),
  FOREIGN KEY (tenant_id, reservation_id) REFERENCES stock_reservations (tenant_id, id)
);

CREATE FUNCTION sales_status_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status = OLD.status THEN RETURN NEW; END IF;
  IF TG_TABLE_NAME = 'quotations' AND (OLD.status, NEW.status) IN (
       ('draft', 'sent'), ('sent', 'accepted'), ('sent', 'rejected'), ('sent', 'expired')) THEN
    RETURN NEW;
  END IF;
  IF TG_TABLE_NAME = 'sales_orders' AND (OLD.status, NEW.status) IN (
       ('draft', 'confirmed'), ('draft', 'cancelled'), ('confirmed', 'cancelled'),
       ('confirmed', 'partially_delivered'), ('confirmed', 'delivered'),
       ('partially_delivered', 'delivered'),
       -- Reversing deliveries moves an order backward.
       ('partially_delivered', 'confirmed'), ('delivered', 'partially_delivered'), ('delivered', 'confirmed')) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION '% cannot go from % to %', TG_TABLE_NAME, OLD.status, NEW.status;
END $$;
CREATE TRIGGER quotations_status_guard BEFORE UPDATE ON quotations FOR EACH ROW EXECUTE FUNCTION sales_status_guard();
CREATE TRIGGER sales_orders_status_guard BEFORE UPDATE ON sales_orders FOR EACH ROW EXECUTE FUNCTION sales_status_guard();

-- A delivery is a posted document: immutable. A reversal is its own immutable row, at most one per delivery.
CREATE TABLE deliveries (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  number         text NOT NULL,
  company_id     uuid NOT NULL,
  sales_order_id uuid NOT NULL,
  warehouse_id   uuid NOT NULL,
  notes          text CHECK (length(notes) <= 1000),
  delivered_by   uuid NOT NULL,
  delivered_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  FOREIGN KEY (tenant_id, sales_order_id) REFERENCES sales_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, warehouse_id) REFERENCES warehouses (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, delivered_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX deliveries_order ON deliveries (tenant_id, sales_order_id);

CREATE TABLE delivery_lines (
  id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id           uuid NOT NULL REFERENCES tenants (id),
  delivery_id         uuid NOT NULL,
  sales_order_line_id uuid NOT NULL,
  product_id          uuid NOT NULL,
  quantity            numeric(18, 4) NOT NULL CHECK (quantity > 0),
  UNIQUE (delivery_id, sales_order_line_id),
  FOREIGN KEY (tenant_id, delivery_id) REFERENCES deliveries (tenant_id, id),
  FOREIGN KEY (tenant_id, sales_order_line_id) REFERENCES sales_order_lines (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

CREATE TABLE delivery_reversals (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  delivery_id uuid NOT NULL,
  reason      text NOT NULL CHECK (btrim(reason) <> '' AND length(reason) <= 500),
  reversed_by uuid NOT NULL,
  reversed_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, delivery_id),
  FOREIGN KEY (tenant_id, delivery_id) REFERENCES deliveries (tenant_id, id),
  FOREIGN KEY (tenant_id, reversed_by) REFERENCES users (tenant_id, id)
);

CREATE TRIGGER deliveries_immutable BEFORE UPDATE OR DELETE ON deliveries FOR EACH ROW EXECUTE FUNCTION forbid_change();
CREATE TRIGGER delivery_lines_immutable BEFORE UPDATE OR DELETE ON delivery_lines FOR EACH ROW EXECUTE FUNCTION forbid_change();
CREATE TRIGGER delivery_reversals_immutable BEFORE UPDATE OR DELETE ON delivery_reversals FOR EACH ROW EXECUTE FUNCTION forbid_change();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['customers', 'quotations', 'quotation_lines', 'sales_orders', 'sales_order_lines',
                           'deliveries', 'delivery_lines', 'delivery_reversals'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON customers, quotations, sales_orders TO atlas_app;
-- Draft lines are rewritten whole, so the line tables allow delete.
GRANT SELECT, INSERT, UPDATE, DELETE ON quotation_lines, sales_order_lines TO atlas_app;
GRANT SELECT, INSERT ON deliveries, delivery_lines, delivery_reversals TO atlas_app;

-- Same seed as 0033 with the sales_clerk role and delivery.write for the storekeeper.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write']),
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
SELECT atlas_seed_standard_roles(id) FROM tenants;
