-- Tamper-evident ledger (ADR 0055): SHA-256 hash chains over posted journal entries (per tenant and company) and audit_logs (per tenant).
-- No compliance claim. A database owner can still rewrite a whole chain; the guarantee is detection against an exported head.
-- atlas:contract-ok all new columns are nullable; the two unique partial indexes are built once on tables this release still reads and writes, and are acknowledged; backfill is a separate idempotent function, not part of this migration.

ALTER TABLE journal_entries ADD COLUMN seq bigint, ADD COLUMN prev_hash bytea, ADD COLUMN entry_hash bytea;
ALTER TABLE audit_logs ADD COLUMN seq bigint, ADD COLUMN prev_hash bytea, ADD COLUMN entry_hash bytea;
-- NOT VALID: only new and changed rows are checked; every existing row has all three NULL.
ALTER TABLE journal_entries ADD CONSTRAINT journal_entries_chain_cols
  CHECK ((seq IS NULL) = (entry_hash IS NULL) AND (seq IS NULL) = (prev_hash IS NULL)) NOT VALID;
ALTER TABLE audit_logs ADD CONSTRAINT audit_logs_chain_cols
  CHECK ((seq IS NULL) = (entry_hash IS NULL) AND (seq IS NULL) = (prev_hash IS NULL)) NOT VALID;
CREATE UNIQUE INDEX journal_entries_chain_seq ON journal_entries (tenant_id, company_id, seq) WHERE seq IS NOT NULL;
CREATE UNIQUE INDEX audit_logs_chain_seq ON audit_logs (tenant_id, seq) WHERE seq IS NOT NULL;

-- One row per chain: 'audit' or 'journal:<company id>'. Locked FOR UPDATE by every writer of the chain, so chains never fork.
CREATE TABLE ledger_chain_heads (
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  chain            text NOT NULL CHECK (chain = 'audit' OR chain ~ '^journal:[0-9a-f-]{36}$'),
  last_seq         bigint NOT NULL CHECK (last_seq >= 0),
  last_hash        bytea NOT NULL,
  genesis_hash     bytea NOT NULL,
  chain_started_at timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (tenant_id, chain)
);
-- Results of `verify`, kept so the status page can show the last one. Append-only.
CREATE TABLE ledger_chain_verifications (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  chain        text NOT NULL,
  ok           boolean NOT NULL,
  rows_checked bigint NOT NULL,
  detail       jsonb NOT NULL DEFAULT '{}',
  verified_by  uuid,
  verified_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, verified_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX ledger_chain_verifications_latest ON ledger_chain_verifications (tenant_id, chain, verified_at DESC);
CREATE FUNCTION ledger_verifications_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'ledger_chain_verifications is append-only'; END $$;
CREATE TRIGGER ledger_verifications_no_change BEFORE UPDATE OR DELETE ON ledger_chain_verifications
  FOR EACH ROW EXECUTE FUNCTION ledger_verifications_immutable();

ALTER TABLE ledger_chain_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE ledger_chain_verifications ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON ledger_chain_heads
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
CREATE POLICY tenant_isolation ON ledger_chain_verifications
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The app role can read heads but never write them: only the definer functions below move a chain.
GRANT SELECT ON ledger_chain_heads TO atlas_app;
GRANT SELECT, INSERT ON ledger_chain_verifications TO atlas_app;

-- Canonical bytes, version 1 (documented in ADR 0055). Every field is `<utf-8 byte length>:<value>`, `-` for NULL.
CREATE FUNCTION ledger_enc(v text) RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE WHEN v IS NULL THEN '-' ELSE octet_length(convert_to(v, 'UTF8'))::text || ':' || v END $$;
-- UTC with microseconds, whatever the session time zone is.
CREATE FUNCTION ledger_ts(t timestamptz) RETURNS text LANGUAGE sql IMMUTABLE AS $$
  SELECT to_char(t AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') $$;
CREATE FUNCTION ledger_genesis(p_tenant uuid, p_chain text) RETURNS bytea LANGUAGE sql IMMUTABLE AS $$
  SELECT sha256(convert_to(ledger_enc('atlas.ledger.v1') || ledger_enc('genesis') || ledger_enc(p_tenant::text) || ledger_enc(p_chain), 'UTF8')) $$;

CREATE FUNCTION ledger_journal_hash(e journal_entries, p_seq bigint, p_prev bytea) RETURNS bytea LANGUAGE plpgsql STABLE AS $$
DECLARE
  n bigint;
  body text;
BEGIN
  SELECT count(*), coalesce(string_agg(
           ledger_enc(l.line_no::text) || ledger_enc(l.account_id::text) || ledger_enc(l.debit::text) || ledger_enc(l.credit::text)
           || ledger_enc(l.cost_centre_id::text) || ledger_enc(l.description), '' ORDER BY l.line_no), '')
    INTO n, body FROM journal_lines l WHERE l.tenant_id = e.tenant_id AND l.entry_id = e.id;
  RETURN sha256(convert_to(
    ledger_enc('atlas.ledger.v1') || ledger_enc('journal') || ledger_enc(e.tenant_id::text) || ledger_enc(e.company_id::text)
    || ledger_enc(e.id::text) || ledger_enc(e.number) || ledger_enc(to_char(e.entry_date, 'YYYY-MM-DD')) || ledger_enc(e.currency)
    || ledger_enc(e.memo) || ledger_enc(e.reverses_id::text) || ledger_enc(p_seq::text) || ledger_enc(ledger_ts(e.posted_at))
    || ledger_enc(e.posted_by::text) || ledger_enc(encode(p_prev, 'hex')) || ledger_enc(n::text) || body, 'UTF8'));
END $$;

CREATE FUNCTION ledger_audit_hash(a audit_logs, p_seq bigint, p_prev bytea) RETURNS bytea LANGUAGE sql IMMUTABLE AS $$
  SELECT sha256(convert_to(
    ledger_enc('atlas.ledger.v1') || ledger_enc('audit') || ledger_enc(a.tenant_id::text) || ledger_enc(a.id::text)
    || ledger_enc(p_seq::text) || ledger_enc(a.actor_user_id::text) || ledger_enc(a.action) || ledger_enc(a.entity_type)
    || ledger_enc(a.entity_id::text) || ledger_enc(a.request_id) || ledger_enc(a.metadata::text) || ledger_enc(ledger_ts(a.created_at))
    || ledger_enc(a.actor_kind) || ledger_enc(encode(p_prev, 'hex')), 'UTF8')) $$;

-- Chains the rows that exist before the chain starts, in a stable order, so live rows always follow them. Caller holds the head lock.
CREATE FUNCTION ledger_chain_backfill_chain(p_tenant uuid, p_chain text) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  h ledger_chain_heads;
  a audit_logs;
  e journal_entries;
  s bigint;
  x bytea;
BEGIN
  SELECT * INTO h FROM ledger_chain_heads WHERE tenant_id = p_tenant AND chain = p_chain;
  s := h.last_seq; x := h.last_hash;
  IF p_chain = 'audit' THEN
    FOR a IN SELECT * FROM audit_logs WHERE tenant_id = p_tenant AND seq IS NULL ORDER BY created_at, id LOOP
      s := s + 1;
      UPDATE audit_logs SET seq = s, prev_hash = x, entry_hash = ledger_audit_hash(a, s, x) WHERE id = a.id
        RETURNING entry_hash INTO x;
    END LOOP;
  ELSE
    FOR e IN SELECT * FROM journal_entries WHERE tenant_id = p_tenant AND company_id = substr(p_chain, 9)::uuid
                AND status = 'posted' AND seq IS NULL ORDER BY posted_at, id LOOP
      s := s + 1;
      UPDATE journal_entries SET seq = s, prev_hash = x, entry_hash = ledger_journal_hash(e, s, x) WHERE id = e.id
        RETURNING entry_hash INTO x;
    END LOOP;
  END IF;
  UPDATE ledger_chain_heads SET last_seq = s, last_hash = x, updated_at = now() WHERE tenant_id = p_tenant AND chain = p_chain;
END $$;

-- Returns the chain's head row, locked. The writer that creates the head also chains existing history (waiters queue behind it).
CREATE FUNCTION ledger_chain_lock(p_tenant uuid, p_chain text) RETURNS ledger_chain_heads
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  h ledger_chain_heads;
  g bytea := ledger_genesis(p_tenant, p_chain);
  made integer;
BEGIN
  INSERT INTO ledger_chain_heads (tenant_id, chain, last_seq, last_hash, genesis_hash) VALUES (p_tenant, p_chain, 0, g, g)
    ON CONFLICT DO NOTHING;
  GET DIAGNOSTICS made = ROW_COUNT;
  SELECT * INTO h FROM ledger_chain_heads WHERE tenant_id = p_tenant AND chain = p_chain FOR UPDATE;
  IF made = 1 THEN
    PERFORM ledger_chain_backfill_chain(p_tenant, p_chain);
    SELECT * INTO h FROM ledger_chain_heads WHERE tenant_id = p_tenant AND chain = p_chain;
  END IF;
  RETURN h;
END $$;

-- Idempotent: starts the chains of one tenant (audit and every company with posted entries) and chains existing rows. Returns rows chained.
CREATE FUNCTION ledger_chain_backfill(p_tenant uuid) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  before bigint;
  after bigint;
  c uuid;
BEGIN
  SELECT (SELECT count(*) FROM audit_logs WHERE tenant_id = p_tenant AND seq IS NULL)
       + (SELECT count(*) FROM journal_entries WHERE tenant_id = p_tenant AND status = 'posted' AND seq IS NULL) INTO before;
  PERFORM ledger_chain_lock(p_tenant, 'audit');
  FOR c IN SELECT DISTINCT company_id FROM journal_entries WHERE tenant_id = p_tenant AND status = 'posted' LOOP
    PERFORM ledger_chain_lock(p_tenant, 'journal:' || c::text);
  END LOOP;
  SELECT (SELECT count(*) FROM audit_logs WHERE tenant_id = p_tenant AND seq IS NULL)
       + (SELECT count(*) FROM journal_entries WHERE tenant_id = p_tenant AND status = 'posted' AND seq IS NULL) INTO after;
  RETURN before - after;
END $$;

-- Audit rows: chained as they are written.
CREATE FUNCTION audit_logs_chain() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE h ledger_chain_heads;
BEGIN
  h := ledger_chain_lock(NEW.tenant_id, 'audit');
  NEW.seq := h.last_seq + 1;
  NEW.prev_hash := h.last_hash;
  NEW.entry_hash := ledger_audit_hash(NEW, NEW.seq, h.last_hash);
  UPDATE ledger_chain_heads SET last_seq = NEW.seq, last_hash = NEW.entry_hash, updated_at = now()
   WHERE tenant_id = NEW.tenant_id AND chain = 'audit';
  RETURN NEW;
END $$;
CREATE TRIGGER audit_logs_chain BEFORE INSERT ON audit_logs FOR EACH ROW EXECUTE FUNCTION audit_logs_chain();

-- Still append-only; the one exception is the backfill giving an unchained row its seq, with every other column unchanged.
CREATE OR REPLACE FUNCTION audit_logs_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND OLD.seq IS NULL AND NEW.seq IS NOT NULL
     AND to_jsonb(NEW) - 'seq' - 'prev_hash' - 'entry_hash' = to_jsonb(OLD) - 'seq' - 'prev_hash' - 'entry_hash' THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'audit_logs is append-only';
END $$;

-- Journal entries: the chain link is made when the entry goes draft -> posted, after je_guard has checked the period (triggers fire by name).
CREATE FUNCTION je_zchain() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE h ledger_chain_heads;
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.status <> 'draft' THEN
      RAISE EXCEPTION 'a journal entry is written as a draft and then posted';
    END IF;
    NEW.seq := NULL; NEW.prev_hash := NULL; NEW.entry_hash := NULL;
    RETURN NEW;
  END IF;
  IF OLD.status = 'draft' AND NEW.status = 'posted' THEN
    -- Always the audit head first, then the journal head: every posting also writes an audit row, so one order avoids deadlocks.
    PERFORM ledger_chain_lock(NEW.tenant_id, 'audit');
    h := ledger_chain_lock(NEW.tenant_id, 'journal:' || NEW.company_id::text);
    NEW.seq := h.last_seq + 1;
    NEW.prev_hash := h.last_hash;
    NEW.entry_hash := ledger_journal_hash(NEW, NEW.seq, h.last_hash);
    UPDATE ledger_chain_heads SET last_seq = NEW.seq, last_hash = NEW.entry_hash, updated_at = now()
     WHERE tenant_id = NEW.tenant_id AND chain = 'journal:' || NEW.company_id::text;
  ELSIF OLD.status = 'draft' THEN
    NEW.seq := NULL; NEW.prev_hash := NULL; NEW.entry_hash := NULL;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER je_zchain BEFORE INSERT OR UPDATE ON journal_entries FOR EACH ROW EXECUTE FUNCTION je_zchain();

-- 0033's guard plus the backfill exception (an unchained posted entry gets its seq, nothing else changes).
CREATE OR REPLACE FUNCTION je_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  p fiscal_periods;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'journal entries are never deleted';
  END IF;
  IF OLD.status = 'posted' AND OLD.seq IS NULL AND NEW.seq IS NOT NULL
     AND to_jsonb(NEW) - 'seq' - 'prev_hash' - 'entry_hash' = to_jsonb(OLD) - 'seq' - 'prev_hash' - 'entry_hash' THEN
    RETURN NEW;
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

-- Lines of a posted entry were protected by grants only; now by a trigger too (the hash covers them).
CREATE FUNCTION jl_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM journal_entries WHERE tenant_id = OLD.tenant_id AND id = OLD.entry_id AND status = 'posted') THEN
    RAISE EXCEPTION 'the lines of a posted journal entry cannot be changed';
  END IF;
  RETURN CASE TG_OP WHEN 'DELETE' THEN OLD ELSE NEW END;
END $$;
CREATE TRIGGER jl_immutable BEFORE UPDATE OR DELETE ON journal_lines FOR EACH ROW EXECUTE FUNCTION jl_immutable();

-- Only the triggers and the operator tool (owner role) call these; the app role must not start or move another tenant's chain.
REVOKE ALL ON FUNCTION ledger_chain_lock(uuid, text), ledger_chain_backfill_chain(uuid, text), ledger_chain_backfill(uuid),
  audit_logs_chain(), je_zchain() FROM PUBLIC;

INSERT INTO permissions (code) VALUES ('audit.read') ON CONFLICT DO NOTHING;

-- Same seed as 0053; audit.read is not part of the @read wildcard (admin gets it through '*') and goes to the accountant explicitly.
CREATE OR REPLACE FUNCTION atlas_seed_standard_roles(p_tenant uuid) RETURNS void
LANGUAGE plpgsql AS $$
DECLARE
  r record;
  v_role uuid;
BEGIN
  FOR r IN SELECT * FROM (VALUES
    ('admin',       ARRAY['*']),
    ('buyer',       ARRAY['@read', 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write', 'report.write', 'partner.write', 'partner_message.send']),
    ('approver',    ARRAY['@read', 'purchase_order.approve', 'requisition.approve', 'stock.post_count', 'report.write']),
    ('storekeeper', ARRAY['@read', 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write', 'report.write']),
    ('accountant',  ARRAY['@read', 'account.write', 'journal.write', 'journal.post', 'period.close',
    'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write',
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write', 'audit.read']),
    ('sales_clerk', ARRAY['@read', 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write', 'report.write', 'partner.write', 'partner_message.send']),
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
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read', 'audit.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
SELECT atlas_seed_standard_roles(id) FROM tenants;
