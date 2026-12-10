-- Accounts receivable (ADR 0038): customer invoices from deliveries, receipts, account mapping. No compliance claim for any country.

ALTER TABLE finance_account_settings
  ADD COLUMN receivable_account_id uuid,
  ADD COLUMN revenue_account_id    uuid,
  ADD FOREIGN KEY (tenant_id, company_id, receivable_account_id) REFERENCES accounts (tenant_id, company_id, id),
  ADD FOREIGN KEY (tenant_id, company_id, revenue_account_id) REFERENCES accounts (tenant_id, company_id, id);
GRANT UPDATE (receivable_account_id, revenue_account_id) ON finance_account_settings TO atlas_app;

CREATE TABLE customer_invoices (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  company_id       uuid NOT NULL,
  -- Internal number, per company (CI-000001).
  number           text NOT NULL,
  customer_id      uuid NOT NULL,
  sales_order_id   uuid NOT NULL,
  invoice_date     date NOT NULL,
  due_date         date NOT NULL,
  currency         text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  status           text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted', 'void')),
  subtotal         numeric(18, 2) NOT NULL CHECK (subtotal >= 0),
  -- Carried from the per-line rates as data; this slice has no tax accounting.
  tax_total        numeric(18, 2) NOT NULL CHECK (tax_total >= 0),
  total            numeric(18, 2) NOT NULL CHECK (total > 0 AND total = subtotal + tax_total),
  created_by       uuid NOT NULL,
  created_at       timestamptz NOT NULL DEFAULT now(),
  posted_by        uuid,
  posted_at        timestamptz,
  journal_entry_id uuid,
  voided_by        uuid,
  voided_at        timestamptz,
  void_entry_id    uuid,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK (due_date >= invoice_date),
  CHECK ((status <> 'draft') = (posted_by IS NOT NULL AND posted_at IS NOT NULL AND journal_entry_id IS NOT NULL)),
  CHECK ((status = 'void') = (voided_by IS NOT NULL AND voided_at IS NOT NULL AND void_entry_id IS NOT NULL)),
  -- Segregation of duties: the person who entered the invoice never posts it.
  CHECK (posted_by IS NULL OR posted_by <> created_by),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, sales_order_id) REFERENCES sales_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, voided_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, journal_entry_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, void_entry_id) REFERENCES journal_entries (tenant_id, id)
);
CREATE INDEX customer_invoices_list ON customer_invoices (tenant_id, company_id, created_at DESC);
CREATE INDEX customer_invoices_order ON customer_invoices (tenant_id, sales_order_id);

-- One line per delivery line (a delivery plus an order line); the quantity may be part of what was delivered.
CREATE TABLE customer_invoice_lines (
  id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id           uuid NOT NULL REFERENCES tenants (id),
  invoice_id          uuid NOT NULL,
  line_no             integer NOT NULL CHECK (line_no > 0),
  delivery_id         uuid NOT NULL,
  sales_order_line_id uuid NOT NULL,
  product_id          uuid NOT NULL,
  quantity            numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price          numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  -- One optional rate per line, in percent, stored explicitly (ADR 0038 item 3).
  tax_rate            numeric(5, 2) NOT NULL DEFAULT 0 CHECK (tax_rate >= 0 AND tax_rate <= 100),
  line_total          numeric(18, 2) GENERATED ALWAYS AS (round(quantity * unit_price, 2)) STORED,
  tax_amount          numeric(18, 2) NOT NULL CHECK (tax_amount >= 0),
  UNIQUE (tenant_id, invoice_id, line_no),
  UNIQUE (tenant_id, invoice_id, delivery_id, sales_order_line_id),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES customer_invoices (tenant_id, id),
  FOREIGN KEY (tenant_id, delivery_id) REFERENCES deliveries (tenant_id, id),
  FOREIGN KEY (tenant_id, sales_order_line_id) REFERENCES sales_order_lines (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);
CREATE INDEX customer_invoice_lines_delivery ON customer_invoice_lines (tenant_id, delivery_id);

CREATE TABLE customer_receipts (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  company_id       uuid NOT NULL,
  number           text NOT NULL,
  customer_id      uuid NOT NULL,
  receipt_date     date NOT NULL,
  currency         text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  amount           numeric(18, 2) NOT NULL CHECK (amount > 0),
  reference        text CHECK (length(reference) <= 100),
  status           text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted')),
  created_by       uuid NOT NULL,
  created_at       timestamptz NOT NULL DEFAULT now(),
  posted_by        uuid,
  posted_at        timestamptz,
  journal_entry_id uuid,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK ((status = 'posted') = (posted_by IS NOT NULL AND posted_at IS NOT NULL AND journal_entry_id IS NOT NULL)),
  CHECK (posted_by IS NULL OR posted_by <> created_by),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, journal_entry_id) REFERENCES journal_entries (tenant_id, id)
);
CREATE INDEX customer_receipts_list ON customer_receipts (tenant_id, company_id, created_at DESC);

CREATE TABLE receipt_allocations (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  receipt_id uuid NOT NULL,
  invoice_id uuid NOT NULL,
  amount     numeric(18, 2) NOT NULL CHECK (amount > 0),
  UNIQUE (tenant_id, receipt_id, invoice_id),
  FOREIGN KEY (tenant_id, receipt_id) REFERENCES customer_receipts (tenant_id, id),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES customer_invoices (tenant_id, id)
);
CREATE INDEX receipt_allocations_invoice ON receipt_allocations (tenant_id, invoice_id);

-- Invoice lines and allocations are written with their draft document only.
CREATE FUNCTION ar_child_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  IF TG_TABLE_NAME = 'customer_invoice_lines' THEN
    SELECT status INTO st FROM customer_invoices WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id;
  ELSE
    SELECT status INTO st FROM customer_receipts WHERE tenant_id = NEW.tenant_id AND id = NEW.receipt_id;
  END IF;
  IF st <> 'draft' THEN
    RAISE EXCEPTION 'a posted document cannot be changed';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER ar_child_guard BEFORE INSERT ON customer_invoice_lines FOR EACH ROW EXECUTE FUNCTION ar_child_guard();
CREATE TRIGGER ar_child_guard BEFORE INSERT ON receipt_allocations FOR EACH ROW EXECUTE FUNCTION ar_child_guard();

-- Documents are never deleted; invoices go draft -> posted -> void only, receipts draft -> posted.
CREATE FUNCTION ar_doc_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'accounts receivable documents are never deleted';
  END IF;
  IF NEW.status <> OLD.status AND (OLD.status, NEW.status) NOT IN (('draft', 'posted'), ('posted', 'void')) THEN
    RAISE EXCEPTION '% cannot go from % to %', TG_TABLE_NAME, OLD.status, NEW.status;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER ar_doc_guard BEFORE UPDATE OR DELETE ON customer_invoices FOR EACH ROW EXECUTE FUNCTION ar_doc_guard();
CREATE TRIGGER ar_doc_guard BEFORE UPDATE OR DELETE ON customer_receipts FOR EACH ROW EXECUTE FUNCTION ar_doc_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['customer_invoices', 'customer_invoice_lines', 'customer_receipts', 'receipt_allocations'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO atlas_app', t);
  END LOOP;
END $$;
-- Column-level grants: content never changes after it is written, only the lifecycle columns.
GRANT UPDATE (status, posted_by, posted_at, journal_entry_id, voided_by, voided_at, void_entry_id) ON customer_invoices TO atlas_app;
GRANT UPDATE (status, posted_by, posted_at, journal_entry_id) ON customer_receipts TO atlas_app;

INSERT INTO permissions (code) VALUES
  ('customer_invoice.read'), ('customer_invoice.write'), ('customer_invoice.post'), ('receipt.write'), ('receipt.post')
ON CONFLICT DO NOTHING;

-- Same seed as 0040 plus receivables: the accountant enters and posts invoices and receipts, the sales clerk enters
-- (and, through @read, reads) invoices but never posts them.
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
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write']),
    ('production_planner', ARRAY['@read', 'bom.write', 'production_order.write', 'production_order.release', 'production_order.complete']),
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
