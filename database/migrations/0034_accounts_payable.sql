-- Accounts payable (ADR 0031): account mapping, match tolerance, supplier invoices, payments. No compliance claim for any country.

-- Per-company mapping used when posting. A column left NULL means "not set yet" and posting refuses.
CREATE TABLE finance_account_settings (
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  company_id         uuid NOT NULL,
  payable_account_id uuid,
  grni_account_id    uuid,
  expense_account_id uuid,
  bank_account_id    uuid,
  updated_by         uuid NOT NULL,
  updated_at         timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, company_id),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, payable_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, company_id, grni_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, company_id, expense_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, company_id, bank_account_id) REFERENCES accounts (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

-- One row per tenant; no row means tolerance 0. Percent applied to quantity and unit price in the three-way match.
CREATE TABLE finance_ap_settings (
  tenant_id               uuid PRIMARY KEY REFERENCES tenants (id),
  match_tolerance_percent numeric(5, 2) NOT NULL DEFAULT 0 CHECK (match_tolerance_percent >= 0 AND match_tolerance_percent <= 100),
  updated_by              uuid NOT NULL,
  updated_at              timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE supplier_invoices (
  id                      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id               uuid NOT NULL REFERENCES tenants (id),
  company_id              uuid NOT NULL,
  -- Internal number, per company (SI-000001).
  number                  text NOT NULL,
  supplier_id             uuid NOT NULL,
  -- The supplier's own number for the invoice.
  supplier_invoice_number text NOT NULL CHECK (btrim(supplier_invoice_number) <> '' AND length(supplier_invoice_number) <= 50),
  purchase_order_id       uuid NOT NULL,
  invoice_date            date NOT NULL,
  due_date                date NOT NULL,
  currency                text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  status                  text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted', 'cancelled')),
  subtotal                numeric(18, 2) NOT NULL CHECK (subtotal >= 0),
  -- Carried from the order lines' tax rates as data; this slice has no tax accounting.
  tax_total               numeric(18, 2) NOT NULL CHECK (tax_total >= 0),
  total                   numeric(18, 2) NOT NULL CHECK (total > 0 AND total = subtotal + tax_total),
  created_by              uuid NOT NULL,
  created_at              timestamptz NOT NULL DEFAULT now(),
  posted_by               uuid,
  posted_at               timestamptz,
  journal_entry_id        uuid,
  match_override_reason   text CHECK (btrim(match_override_reason) <> '' AND length(match_override_reason) <= 500),
  match_overridden_by     uuid,
  cancelled_by            uuid,
  cancelled_at            timestamptz,
  cancel_entry_id         uuid,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  UNIQUE (tenant_id, supplier_id, supplier_invoice_number),
  CHECK (due_date >= invoice_date),
  CHECK ((status <> 'draft') = (posted_by IS NOT NULL AND posted_at IS NOT NULL AND journal_entry_id IS NOT NULL)),
  CHECK ((status = 'cancelled') = (cancelled_by IS NOT NULL AND cancelled_at IS NOT NULL AND cancel_entry_id IS NOT NULL)),
  CHECK ((match_override_reason IS NULL) = (match_overridden_by IS NULL)),
  -- Segregation of duties: the person who entered the invoice never posts it.
  CHECK (posted_by IS NULL OR posted_by <> created_by),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, supplier_id) REFERENCES suppliers (tenant_id, id),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, match_overridden_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, cancelled_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, journal_entry_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, cancel_entry_id) REFERENCES journal_entries (tenant_id, id)
);
CREATE INDEX supplier_invoices_list ON supplier_invoices (tenant_id, company_id, created_at DESC);
CREATE INDEX supplier_invoices_po ON supplier_invoices (tenant_id, purchase_order_id);

CREATE TABLE supplier_invoice_lines (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  invoice_id uuid NOT NULL,
  line_no    integer NOT NULL CHECK (line_no > 0),
  -- The order line this invoice line is matched against.
  po_line_no integer NOT NULL CHECK (po_line_no > 0),
  product_id uuid NOT NULL,
  quantity   numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  line_total numeric(18, 2) GENERATED ALWAYS AS (round(quantity * unit_price, 2)) STORED,
  tax_amount numeric(18, 2) NOT NULL CHECK (tax_amount >= 0),
  UNIQUE (tenant_id, invoice_id, line_no),
  UNIQUE (tenant_id, invoice_id, po_line_no),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES supplier_invoices (tenant_id, id),
  FOREIGN KEY (tenant_id, product_id) REFERENCES products (tenant_id, id)
);

CREATE TABLE supplier_payments (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  company_id       uuid NOT NULL,
  number           text NOT NULL,
  supplier_id      uuid NOT NULL,
  payment_date     date NOT NULL,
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
  FOREIGN KEY (tenant_id, supplier_id) REFERENCES suppliers (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, journal_entry_id) REFERENCES journal_entries (tenant_id, id)
);
CREATE INDEX supplier_payments_list ON supplier_payments (tenant_id, company_id, created_at DESC);

CREATE TABLE payment_allocations (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  payment_id uuid NOT NULL,
  invoice_id uuid NOT NULL,
  amount     numeric(18, 2) NOT NULL CHECK (amount > 0),
  UNIQUE (tenant_id, payment_id, invoice_id),
  FOREIGN KEY (tenant_id, payment_id) REFERENCES supplier_payments (tenant_id, id),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES supplier_invoices (tenant_id, id)
);
CREATE INDEX payment_allocations_invoice ON payment_allocations (tenant_id, invoice_id);

-- Invoice lines and allocations are written with their draft document only.
CREATE FUNCTION ap_child_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  IF TG_TABLE_NAME = 'supplier_invoice_lines' THEN
    SELECT status INTO st FROM supplier_invoices WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id;
  ELSE
    SELECT status INTO st FROM supplier_payments WHERE tenant_id = NEW.tenant_id AND id = NEW.payment_id;
  END IF;
  IF st <> 'draft' THEN
    RAISE EXCEPTION 'a posted document cannot be changed';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER ap_child_guard BEFORE INSERT ON supplier_invoice_lines FOR EACH ROW EXECUTE FUNCTION ap_child_guard();
CREATE TRIGGER ap_child_guard BEFORE INSERT ON payment_allocations FOR EACH ROW EXECUTE FUNCTION ap_child_guard();

-- Documents are never deleted; invoices go draft -> posted -> cancelled only, payments draft -> posted.
CREATE FUNCTION ap_doc_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'accounts payable documents are never deleted';
  END IF;
  IF NEW.status <> OLD.status AND (OLD.status, NEW.status) NOT IN (('draft', 'posted'), ('posted', 'cancelled')) THEN
    RAISE EXCEPTION '% cannot go from % to %', TG_TABLE_NAME, OLD.status, NEW.status;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER ap_doc_guard BEFORE UPDATE OR DELETE ON supplier_invoices FOR EACH ROW EXECUTE FUNCTION ap_doc_guard();
CREATE TRIGGER ap_doc_guard BEFORE UPDATE OR DELETE ON supplier_payments FOR EACH ROW EXECUTE FUNCTION ap_doc_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['finance_account_settings', 'finance_ap_settings', 'supplier_invoices', 'supplier_invoice_lines',
                           'supplier_payments', 'payment_allocations'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO atlas_app', t);
  END LOOP;
END $$;
-- Column-level grants keep the rules honest without the triggers: content never changes after it is written.
GRANT UPDATE (payable_account_id, grni_account_id, expense_account_id, bank_account_id, updated_by, updated_at) ON finance_account_settings TO atlas_app;
GRANT UPDATE (match_tolerance_percent, updated_by, updated_at) ON finance_ap_settings TO atlas_app;
GRANT UPDATE (status, posted_by, posted_at, journal_entry_id, match_override_reason, match_overridden_by,
              cancelled_by, cancelled_at, cancel_entry_id) ON supplier_invoices TO atlas_app;
GRANT UPDATE (status, posted_by, posted_at, journal_entry_id) ON supplier_payments TO atlas_app;

INSERT INTO permissions (code) VALUES
  ('supplier_invoice.write'), ('supplier_invoice.post'), ('supplier_invoice.override_match'), ('payment.write'), ('payment.post'),
  ('finance.settings')
ON CONFLICT DO NOTHING;

-- Same seed as 0033 plus accounts payable for the accountant. Overriding a failed match and changing the
-- account mapping or tolerance are admin only.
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
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
                          'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post']),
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
