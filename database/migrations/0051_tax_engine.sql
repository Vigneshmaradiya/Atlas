-- Tax engine (ADR 0043): codes, groups, per-company tax accounts, line tax, exemptions, snapshots. No compliance claim for any country.
CREATE TABLE tax_settings (
  tenant_id     uuid PRIMARY KEY REFERENCES tenants (id),
  rounding_mode text NOT NULL DEFAULT 'line' CHECK (rounding_mode IN ('line', 'document')),
  updated_by    uuid NOT NULL,
  updated_at    timestamptz NOT NULL DEFAULT now(),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE tax_codes (
  id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id       uuid NOT NULL REFERENCES tenants (id),
  code            text NOT NULL CHECK (btrim(code) <> '' AND length(code) <= 20),
  name            text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 100),
  rate            numeric(7, 4) NOT NULL CHECK (rate >= 0 AND rate <= 100),
  kind            text NOT NULL CHECK (kind IN ('output', 'input')),
  price_inclusive boolean NOT NULL DEFAULT false,
  valid_from      date,
  valid_to        date,
  active          boolean NOT NULL DEFAULT true,
  -- Loaded from an illustrative preset (not legal advice).
  illustrative    boolean NOT NULL DEFAULT false,
  created_by      uuid NOT NULL,
  created_at      timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, code),
  UNIQUE (tenant_id, id, kind),
  CHECK (valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

-- The account a code posts to, per company: output -> liability, input -> asset (checked by the API).
CREATE TABLE tax_code_accounts (
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  tax_code_id uuid NOT NULL,
  company_id  uuid NOT NULL,
  account_id  uuid NOT NULL,
  PRIMARY KEY (tenant_id, tax_code_id, company_id),
  FOREIGN KEY (tenant_id, tax_code_id) REFERENCES tax_codes (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, account_id) REFERENCES accounts (tenant_id, company_id, id)
);

CREATE TABLE tax_groups (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  code        text NOT NULL CHECK (btrim(code) <> '' AND length(code) <= 20),
  name        text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 100),
  kind        text NOT NULL CHECK (kind IN ('output', 'input')),
  compounding boolean NOT NULL DEFAULT false,
  active      boolean NOT NULL DEFAULT true,
  created_by  uuid NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, code),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE tax_group_members (
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  group_id    uuid NOT NULL,
  position    integer NOT NULL CHECK (position > 0),
  tax_code_id uuid NOT NULL,
  kind        text NOT NULL,
  PRIMARY KEY (tenant_id, group_id, position),
  UNIQUE (tenant_id, group_id, tax_code_id),
  FOREIGN KEY (tenant_id, group_id) REFERENCES tax_groups (tenant_id, id),
  -- A member has the same kind as its group (the kind is copied here so a composite FK can pin it).
  FOREIGN KEY (tenant_id, tax_code_id, kind) REFERENCES tax_codes (tenant_id, id, kind)
);

-- Exemptions and per-product defaults. Defaults are per side because one product is both bought and sold.
ALTER TABLE customers
  ADD COLUMN tax_exempt boolean NOT NULL DEFAULT false,
  ADD COLUMN tax_exempt_reason text CHECK (length(tax_exempt_reason) <= 200),
  ADD CHECK (NOT tax_exempt OR btrim(coalesce(tax_exempt_reason, '')) <> '');
ALTER TABLE suppliers
  ADD COLUMN tax_exempt boolean NOT NULL DEFAULT false,
  ADD COLUMN tax_exempt_reason text CHECK (length(tax_exempt_reason) <= 200),
  ADD CHECK (NOT tax_exempt OR btrim(coalesce(tax_exempt_reason, '')) <> '');
ALTER TABLE products
  ADD COLUMN default_output_tax_code_id uuid,
  ADD COLUMN default_input_tax_code_id uuid,
  ADD FOREIGN KEY (tenant_id, default_output_tax_code_id) REFERENCES tax_codes (tenant_id, id),
  ADD FOREIGN KEY (tenant_id, default_input_tax_code_id) REFERENCES tax_codes (tenant_id, id);

-- Line tax on documents: a code or a group (not both), the computed tax and, on sales lines, inclusive pricing.
DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['purchase_order_lines', 'quotation_lines', 'sales_order_lines', 'supplier_invoice_lines', 'customer_invoice_lines'] LOOP
    EXECUTE format('ALTER TABLE %I ADD COLUMN tax_code_id uuid, ADD COLUMN tax_group_id uuid,
      ADD FOREIGN KEY (tenant_id, tax_code_id) REFERENCES tax_codes (tenant_id, id),
      ADD FOREIGN KEY (tenant_id, tax_group_id) REFERENCES tax_groups (tenant_id, id),
      ADD CHECK (tax_code_id IS NULL OR tax_group_id IS NULL)', t);
  END LOOP;
END $$;
ALTER TABLE quotation_lines ADD COLUMN tax_inclusive boolean NOT NULL DEFAULT false, ADD COLUMN tax_amount numeric(18, 2) NOT NULL DEFAULT 0 CHECK (tax_amount >= 0);
ALTER TABLE sales_order_lines ADD COLUMN tax_inclusive boolean NOT NULL DEFAULT false, ADD COLUMN tax_amount numeric(18, 2) NOT NULL DEFAULT 0 CHECK (tax_amount >= 0);
ALTER TABLE customer_invoice_lines ADD COLUMN tax_inclusive boolean NOT NULL DEFAULT false;

-- A purchase order line's tax is now written by Rust (codes and groups), no longer a generated column. A row inserted
-- without one (seeds, old tooling) still gets the old per-line formula.
ALTER TABLE purchase_order_lines ALTER COLUMN tax_amount DROP EXPRESSION;
CREATE FUNCTION po_line_tax_default() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.tax_amount IS NULL THEN
    NEW.tax_amount := round(round(NEW.quantity * NEW.unit_price, 2) * NEW.tax_rate / 100, 2);
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER po_line_tax_default BEFORE INSERT ON purchase_order_lines FOR EACH ROW EXECUTE FUNCTION po_line_tax_default();
ALTER TABLE purchase_order_lines ALTER COLUMN tax_amount SET NOT NULL;

-- What each invoice line was taxed with: one row per code (tax_code_id NULL = an ad-hoc rate). Insert-only snapshots.
CREATE TABLE customer_invoice_line_taxes (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  invoice_id  uuid NOT NULL,
  line_no     integer NOT NULL,
  tax_code_id uuid,
  code        text,
  rate        numeric(7, 4) NOT NULL CHECK (rate >= 0 AND rate <= 100),
  base        numeric(18, 2) NOT NULL,
  amount      numeric(18, 2) NOT NULL CHECK (amount >= 0),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES customer_invoices (tenant_id, id),
  FOREIGN KEY (tenant_id, invoice_id, line_no) REFERENCES customer_invoice_lines (tenant_id, invoice_id, line_no),
  FOREIGN KEY (tenant_id, tax_code_id) REFERENCES tax_codes (tenant_id, id)
);
CREATE INDEX customer_invoice_line_taxes_inv ON customer_invoice_line_taxes (tenant_id, invoice_id);
CREATE TABLE supplier_invoice_line_taxes (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  invoice_id  uuid NOT NULL,
  line_no     integer NOT NULL,
  tax_code_id uuid,
  code        text,
  rate        numeric(7, 4) NOT NULL CHECK (rate >= 0 AND rate <= 100),
  base        numeric(18, 2) NOT NULL,
  amount      numeric(18, 2) NOT NULL CHECK (amount >= 0),
  FOREIGN KEY (tenant_id, invoice_id) REFERENCES supplier_invoices (tenant_id, id),
  FOREIGN KEY (tenant_id, invoice_id, line_no) REFERENCES supplier_invoice_lines (tenant_id, invoice_id, line_no),
  FOREIGN KEY (tenant_id, tax_code_id) REFERENCES tax_codes (tenant_id, id)
);
CREATE INDEX supplier_invoice_line_taxes_inv ON supplier_invoice_line_taxes (tenant_id, invoice_id);

-- Backfill: existing ad-hoc rates become component rows, so the report reconciles to old invoices' tax_total.
INSERT INTO customer_invoice_line_taxes (tenant_id, invoice_id, line_no, rate, base, amount)
SELECT tenant_id, invoice_id, line_no, tax_rate, line_total, tax_amount FROM customer_invoice_lines WHERE tax_amount > 0;
INSERT INTO supplier_invoice_line_taxes (tenant_id, invoice_id, line_no, rate, base, amount)
SELECT l.tenant_id, l.invoice_id, l.line_no, pl.tax_rate, l.line_total, l.tax_amount
FROM supplier_invoice_lines l
JOIN supplier_invoices i ON i.tenant_id = l.tenant_id AND i.id = l.invoice_id
JOIN purchase_order_lines pl ON pl.tenant_id = l.tenant_id AND pl.purchase_order_id = i.purchase_order_id AND pl.line_no = l.po_line_no
WHERE l.tax_amount > 0;

-- Component rows are written with their draft invoice only (created after the backfill above).
CREATE FUNCTION tax_child_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  IF TG_TABLE_NAME = 'customer_invoice_line_taxes' THEN
    SELECT status INTO st FROM customer_invoices WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id;
  ELSE
    SELECT status INTO st FROM supplier_invoices WHERE tenant_id = NEW.tenant_id AND id = NEW.invoice_id;
  END IF;
  IF st <> 'draft' THEN
    RAISE EXCEPTION 'a posted document cannot be changed';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER tax_child_guard BEFORE INSERT ON customer_invoice_line_taxes FOR EACH ROW EXECUTE FUNCTION tax_child_guard();
CREATE TRIGGER tax_child_guard BEFORE INSERT ON supplier_invoice_line_taxes FOR EACH ROW EXECUTE FUNCTION tax_child_guard();

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['tax_settings', 'tax_codes', 'tax_code_accounts', 'tax_groups', 'tax_group_members',
                           'customer_invoice_line_taxes', 'supplier_invoice_line_taxes'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
    EXECUTE format('GRANT SELECT, INSERT ON %I TO atlas_app', t);
  END LOOP;
END $$;
-- Only what may change after creation. Documents hold snapshots, so a code's rate can be edited safely.
GRANT UPDATE (rounding_mode, updated_by, updated_at) ON tax_settings TO atlas_app;
GRANT UPDATE (name, rate, price_inclusive, valid_from, valid_to, active) ON tax_codes TO atlas_app;
GRANT UPDATE (account_id) ON tax_code_accounts TO atlas_app;
GRANT UPDATE (name, active) ON tax_groups TO atlas_app;

INSERT INTO permissions (code) VALUES ('tax_code.read'), ('tax_code.write'), ('tax_report.read') ON CONFLICT DO NOTHING;

-- Same seed as 0049 (every grant kept) plus tax_code.write for the accountant. The .read codes arrive through @read.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write', 'report.write']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count', 'report.write']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write', 'report.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write', 'report.write']),
    ('production_planner', ARRAY['@read', 'bom.write', 'production_order.write', 'production_order.release', 'production_order.complete', 'report.write']),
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
