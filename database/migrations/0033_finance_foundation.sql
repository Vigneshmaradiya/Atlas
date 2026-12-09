-- Finance foundation (ADR 0024): chart of accounts, fiscal periods, journal entries. No compliance claim for any country.
CREATE TABLE accounts (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  company_id   uuid NOT NULL,
  code         text NOT NULL CHECK (btrim(code) <> '' AND length(code) <= 20),
  name         text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 200),
  account_type text NOT NULL CHECK (account_type IN ('asset', 'liability', 'equity', 'income', 'expense')),
  -- False for header accounts: they group others and take no postings.
  postable     boolean NOT NULL,
  parent_id    uuid,
  active       boolean NOT NULL DEFAULT true,
  created_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, id),
  UNIQUE (tenant_id, company_id, code),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, company_id, parent_id) REFERENCES accounts (tenant_id, company_id, id)
);

CREATE TABLE fiscal_periods (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  company_id uuid NOT NULL,
  name       text NOT NULL CHECK (btrim(name) <> '' AND length(name) <= 100),
  start_date date NOT NULL,
  end_date   date NOT NULL,
  status     text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
  closed_by  uuid,
  closed_at  timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, name),
  CHECK (end_date >= start_date),
  CHECK ((status = 'closed') = (closed_by IS NOT NULL)),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, closed_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE journal_entries (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  company_id  uuid NOT NULL,
  number      text NOT NULL,
  status      text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'posted')),
  entry_date  date NOT NULL,
  -- One currency per entry; no rate is stored because this slice never converts.
  currency    text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  memo        text CHECK (length(memo) <= 200),
  reverses_id uuid,
  period_id   uuid,
  created_by  uuid NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now(),
  posted_by   uuid,
  posted_at   timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, number),
  CHECK ((status = 'posted') = (posted_by IS NOT NULL AND posted_at IS NOT NULL AND period_id IS NOT NULL)),
  -- Segregation of duties: the creator never posts.
  CHECK (posted_by IS NULL OR posted_by <> created_by),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, reverses_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, period_id) REFERENCES fiscal_periods (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, posted_by) REFERENCES users (tenant_id, id)
);
-- An entry is reversed at most once.
CREATE UNIQUE INDEX journal_entries_reverses ON journal_entries (tenant_id, reverses_id) WHERE reverses_id IS NOT NULL;
CREATE INDEX journal_entries_list ON journal_entries (tenant_id, company_id, created_at DESC);

CREATE TABLE journal_lines (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  entry_id    uuid NOT NULL,
  line_no     integer NOT NULL CHECK (line_no > 0),
  account_id  uuid NOT NULL,
  debit       numeric(18, 4) NOT NULL CHECK (debit >= 0),
  credit      numeric(18, 4) NOT NULL CHECK (credit >= 0),
  description text CHECK (length(description) <= 200),
  UNIQUE (tenant_id, entry_id, line_no),
  -- A line is a debit or a credit, never both and never empty.
  CHECK ((debit > 0) <> (credit > 0)),
  FOREIGN KEY (tenant_id, entry_id) REFERENCES journal_entries (tenant_id, id),
  FOREIGN KEY (tenant_id, account_id) REFERENCES accounts (tenant_id, id)
);
CREATE INDEX journal_lines_account ON journal_lines (tenant_id, account_id);

-- A line may only use an active, postable account of the entry's own company, and only on a draft entry.
CREATE FUNCTION jl_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  e journal_entries;
  a accounts;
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
  RETURN NEW;
END $$;
CREATE TRIGGER jl_guard BEFORE INSERT ON journal_lines FOR EACH ROW EXECUTE FUNCTION jl_guard();

-- Debits equal credits, checked when the transaction commits so lines can be inserted one by one.
CREATE FUNCTION jl_balanced() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  d numeric;
  c numeric;
  n integer;
BEGIN
  SELECT sum(debit), sum(credit), count(*) INTO d, c, n FROM journal_lines WHERE tenant_id = NEW.tenant_id AND entry_id = NEW.entry_id;
  IF d <> c OR n < 2 THEN
    RAISE EXCEPTION 'journal entry is not balanced: debits % credits % over % lines', d, c, n;
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER jl_balanced AFTER INSERT ON journal_lines DEFERRABLE INITIALLY DEFERRED
  FOR EACH ROW EXECUTE FUNCTION jl_balanced();

-- Entries: only draft -> posted is allowed, into an open period covering the date; posted entries never change or go.
CREATE FUNCTION je_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  p fiscal_periods;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'journal entries are never deleted';
  END IF;
  IF OLD.status = 'posted' THEN
    RAISE EXCEPTION 'a posted journal entry cannot be changed; reverse it instead';
  END IF;
  IF (NEW.company_id, NEW.number, NEW.entry_date, NEW.currency, NEW.memo, NEW.reverses_id, NEW.created_by)
       IS DISTINCT FROM (OLD.company_id, OLD.number, OLD.entry_date, OLD.currency, OLD.memo, OLD.reverses_id, OLD.created_by) THEN
    RAISE EXCEPTION 'a journal entry is not edited';
  END IF;
  IF NEW.status = 'posted' THEN
    SELECT * INTO p FROM fiscal_periods WHERE tenant_id = NEW.tenant_id AND id = NEW.period_id;
    IF p.company_id IS DISTINCT FROM NEW.company_id OR NEW.entry_date NOT BETWEEN p.start_date AND p.end_date THEN
      RAISE EXCEPTION 'the entry date is outside its fiscal period';
    END IF;
    IF p.status <> 'open' THEN
      RAISE EXCEPTION 'fiscal period % is closed', p.name;
    END IF;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER je_guard BEFORE UPDATE OR DELETE ON journal_entries FOR EACH ROW EXECUTE FUNCTION je_guard();

ALTER TABLE accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE fiscal_periods ENABLE ROW LEVEL SECURITY;
ALTER TABLE journal_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE journal_lines ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON accounts
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON fiscal_periods
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON journal_entries
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON journal_lines
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);

-- Column-level grants keep the append-only rules honest even without the triggers: lines have no UPDATE or DELETE at all.
GRANT SELECT, INSERT ON accounts, fiscal_periods, journal_entries, journal_lines TO atlas_app;
GRANT UPDATE (name, active) ON accounts TO atlas_app;
GRANT UPDATE (status, closed_by, closed_at) ON fiscal_periods TO atlas_app;
GRANT UPDATE (status, period_id, posted_by, posted_at) ON journal_entries TO atlas_app;

INSERT INTO permissions (code) VALUES
  ('finance.read'), ('account.write'), ('journal.write'), ('journal.post'), ('period.close'), ('period.reopen')
ON CONFLICT DO NOTHING;

-- Same seed as 0028 plus the accountant. Reopening a period is admin only.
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
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close']),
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
