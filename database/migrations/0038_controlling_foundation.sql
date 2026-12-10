-- Controlling foundation (ADR 0035): cost centres, a cost-centre dimension on journal lines, versioned budgets.
-- No compliance claim. Existing posted entries are untouched: the new line column is NULL for them.
ALTER TABLE accounts ADD COLUMN requires_cost_centre boolean NOT NULL DEFAULT false;
ALTER TABLE accounts ADD CONSTRAINT accounts_cc_expense_only CHECK (NOT requires_cost_centre OR account_type = 'expense');
GRANT UPDATE (requires_cost_centre) ON accounts TO atlas_app;

CREATE TABLE cost_centres (
  id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id           uuid NOT NULL REFERENCES tenants (id),
  company_id          uuid NOT NULL,
  code                text NOT NULL CHECK (btrim(code) <> '' AND length(code) <= 20),
  name                text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 200),
  parent_id           uuid,
  responsible_user_id uuid,
  active              boolean NOT NULL DEFAULT true,
  created_at          timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, id),
  UNIQUE (tenant_id, company_id, code),
  CHECK (parent_id IS DISTINCT FROM id),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, parent_id) REFERENCES cost_centres (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, responsible_user_id) REFERENCES users (tenant_id, id)
);

-- A parent chain never loops (the API checks too, for a friendly message).
CREATE FUNCTION cc_no_cycle() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.parent_id IS NOT NULL AND EXISTS (
    WITH RECURSIVE up(id) AS (
      SELECT NEW.parent_id
      UNION
      SELECT c.parent_id FROM cost_centres c JOIN up ON c.id = up.id WHERE c.parent_id IS NOT NULL
    ) SELECT 1 FROM up WHERE id = NEW.id
  ) THEN
    RAISE EXCEPTION 'a cost centre cannot be its own ancestor';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER cc_no_cycle BEFORE INSERT OR UPDATE OF parent_id ON cost_centres FOR EACH ROW EXECUTE FUNCTION cc_no_cycle();

ALTER TABLE journal_lines ADD COLUMN cost_centre_id uuid;
ALTER TABLE journal_lines ADD FOREIGN KEY (tenant_id, cost_centre_id) REFERENCES cost_centres (tenant_id, id);
CREATE INDEX journal_lines_cost_centre ON journal_lines (tenant_id, cost_centre_id) WHERE cost_centre_id IS NOT NULL;

-- Same checks as 0033 plus: a cost centre must be an active one of the entry's company, and a flagged account needs one.
CREATE OR REPLACE FUNCTION jl_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  e journal_entries;
  a accounts;
  cc cost_centres;
BEGIN
  SELECT * INTO e FROM journal_entries WHERE tenant_id = NEW.tenant_id AND id = NEW.entry_id;
  IF e.status <> 'draft' THEN
    RAISE EXCEPTION 'a posted journal entry cannot be changed';
  END IF;
  SELECT * INTO a FROM accounts WHERE tenant_id = NEW.tenant_id AND id = NEW.account_id;
  IF a.company_id <> e.company_id THEN
    RAISE EXCEPTION 'the account belongs to another company';
  END IF;
  IF NOT a.postable THEN
    RAISE EXCEPTION 'account % is a header account and takes no postings', a.code;
  END IF;
  IF NOT a.active THEN
    RAISE EXCEPTION 'account % is inactive', a.code;
  END IF;
  IF NEW.cost_centre_id IS NULL THEN
    IF a.requires_cost_centre THEN
      RAISE EXCEPTION 'account % requires a cost centre', a.code;
    END IF;
  ELSE
    SELECT * INTO cc FROM cost_centres WHERE tenant_id = NEW.tenant_id AND id = NEW.cost_centre_id;
    IF cc.company_id <> e.company_id THEN
      RAISE EXCEPTION 'the cost centre belongs to another company';
    END IF;
    IF NOT cc.active THEN
      RAISE EXCEPTION 'cost centre % is inactive', cc.code;
    END IF;
  END IF;
  RETURN NEW;
END $$;

-- Budgets: one header per company, cost centre, year, currency and version; lines are an annual amount per account.
-- Append-only (no UPDATE or DELETE granted): a change is a new version, and the highest version is current.
CREATE TABLE budgets (
  id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id      uuid NOT NULL REFERENCES tenants (id),
  company_id     uuid NOT NULL,
  cost_centre_id uuid NOT NULL,
  fiscal_year    integer NOT NULL CHECK (fiscal_year BETWEEN 1900 AND 9999),
  currency       text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  version        integer NOT NULL CHECK (version > 0),
  note           text CHECK (length(note) <= 200),
  created_by     uuid NOT NULL,
  created_at     timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, cost_centre_id, fiscal_year, currency, version),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, cost_centre_id) REFERENCES cost_centres (tenant_id, company_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE budget_lines (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  budget_id  uuid NOT NULL,
  account_id uuid NOT NULL,
  amount     numeric(18, 4) NOT NULL CHECK (amount >= 0),
  UNIQUE (tenant_id, budget_id, account_id),
  FOREIGN KEY (tenant_id, budget_id) REFERENCES budgets (tenant_id, id),
  FOREIGN KEY (tenant_id, account_id) REFERENCES accounts (tenant_id, id)
);

ALTER TABLE cost_centres ENABLE ROW LEVEL SECURITY;
ALTER TABLE budgets ENABLE ROW LEVEL SECURITY;
ALTER TABLE budget_lines ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON cost_centres
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON budgets
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON budget_lines
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

GRANT SELECT, INSERT ON cost_centres, budgets, budget_lines TO atlas_app;
GRANT UPDATE (name, parent_id, responsible_user_id, active) ON cost_centres TO atlas_app;

INSERT INTO permissions (code) VALUES
  ('cost_centre.read'), ('cost_centre.write'), ('budget.read'), ('budget.write')
ON CONFLICT DO NOTHING;

-- Same seed as 0035 plus cost_centre.write and budget.write for the accountant.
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
    'cost_centre.write', 'budget.write']),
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
