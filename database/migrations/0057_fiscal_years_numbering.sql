-- Fiscal calendar and gapless numbering of legal documents (ADR 0056). No compliance claim for any country.
-- atlas:contract-ok document_sequences changes its primary key (the previous release's next_number ON CONFLICT no longer matches, ADR 0056); the fiscal_periods and customer_invoices columns are nullable; the UPDATE is the one-off fiscal year backfill.

CREATE TABLE fiscal_years (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  company_id uuid NOT NULL,
  -- Shown in document numbers, e.g. 2026 or 2026-27; limited to characters that are safe in a number and a pattern.
  label      text NOT NULL CHECK (label ~ '^[A-Za-z0-9][A-Za-z0-9._-]{0,19}$'),
  start_date date NOT NULL,
  end_date   date NOT NULL,
  status     text NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'closed')),
  closed_by  uuid,
  closed_at  timestamptz,
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, company_id, id),
  UNIQUE (tenant_id, company_id, label),
  CHECK (end_date >= start_date),
  CHECK ((status = 'closed') = (closed_by IS NOT NULL)),
  FOREIGN KEY (tenant_id, company_id) REFERENCES companies (tenant_id, id),
  FOREIGN KEY (tenant_id, closed_by) REFERENCES users (tenant_id, id)
);
ALTER TABLE fiscal_years ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON fiscal_years
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON fiscal_years TO atlas_app;
GRANT UPDATE (status, closed_by, closed_at) ON fiscal_years TO atlas_app;

-- No two years of a company overlap. A trigger, not an exclusion constraint (that needs the btree_gist extension); the advisory
-- lock makes two concurrent inserts for one company queue.
CREATE FUNCTION fiscal_years_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'fiscal years are never deleted';
  END IF;
  IF TG_OP = 'UPDATE' THEN
    IF (NEW.company_id, NEW.label, NEW.start_date, NEW.end_date) IS DISTINCT FROM (OLD.company_id, OLD.label, OLD.start_date, OLD.end_date) THEN
      RAISE EXCEPTION 'a fiscal year is not edited';
    END IF;
    RETURN NEW;
  END IF;
  PERFORM pg_advisory_xact_lock(hashtextextended('fiscal_years:' || NEW.company_id::text, 57));
  IF EXISTS (SELECT 1 FROM fiscal_years WHERE tenant_id = NEW.tenant_id AND company_id = NEW.company_id
               AND start_date <= NEW.end_date AND end_date >= NEW.start_date) THEN
    RAISE EXCEPTION 'the fiscal year overlaps another fiscal year of this company';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER fiscal_years_guard BEFORE INSERT OR UPDATE OR DELETE ON fiscal_years FOR EACH ROW EXECUTE FUNCTION fiscal_years_guard();

ALTER TABLE fiscal_periods ADD COLUMN fiscal_year_id uuid;
ALTER TABLE fiscal_periods ADD FOREIGN KEY (tenant_id, company_id, fiscal_year_id) REFERENCES fiscal_years (tenant_id, company_id, id);
GRANT UPDATE (fiscal_year_id) ON fiscal_periods TO atlas_app;

-- Backfill: per company, years are the 12 months from the first period's start (a period that runs past the end stretches the
-- year); label YYYY for a January start, else YYYY-YY. Companies without periods get none (they could not post anyway).
DO $$
DECLARE
  r record;
  co uuid;
  fy uuid;
  s date;
  e date;
BEGIN
  ALTER TABLE fiscal_years DISABLE TRIGGER fiscal_years_guard;
  FOR r IN SELECT * FROM fiscal_periods ORDER BY tenant_id, company_id, start_date LOOP
    IF co IS DISTINCT FROM r.company_id OR r.start_date > e THEN
      co := r.company_id;
      s := r.start_date;
      e := (s + interval '1 year' - interval '1 day')::date;
      INSERT INTO fiscal_years (tenant_id, company_id, label, start_date, end_date)
        VALUES (r.tenant_id, co,
                CASE WHEN extract(month FROM s) = 1 AND extract(day FROM s) = 1 THEN extract(year FROM s)::int::text
                     ELSE extract(year FROM s)::int::text || '-' || right(extract(year FROM e)::int::text, 2) END,
                s, e)
        RETURNING id INTO fy;
    END IF;
    IF r.end_date > e THEN
      UPDATE fiscal_years SET end_date = r.end_date WHERE id = fy;
      e := r.end_date;
    END IF;
    UPDATE fiscal_periods SET fiscal_year_id = fy WHERE id = r.id;
  END LOOP;
  ALTER TABLE fiscal_years ENABLE TRIGGER fiscal_years_guard;
  -- A year that ended and whose periods are all closed starts closed.
  UPDATE fiscal_years y SET status = 'closed',
         closed_by = (SELECT p.closed_by FROM fiscal_periods p WHERE p.fiscal_year_id = y.id ORDER BY p.closed_at DESC LIMIT 1),
         closed_at = now()
   WHERE NOT EXISTS (SELECT 1 FROM fiscal_periods p WHERE p.fiscal_year_id = y.id AND p.status = 'open')
     AND y.end_date < current_date;
END $$;

-- One counter row per (company, document type, fiscal year); the year is NULL for types that do not restart (ADR 0056).
ALTER TABLE document_sequences ADD COLUMN fiscal_year_id uuid;
ALTER TABLE document_sequences DROP CONSTRAINT document_sequences_pkey;
ALTER TABLE document_sequences ADD CONSTRAINT document_sequences_key
  UNIQUE NULLS NOT DISTINCT (tenant_id, company_id, doc_type, fiscal_year_id);
ALTER TABLE document_sequences ADD FOREIGN KEY (tenant_id, company_id, fiscal_year_id) REFERENCES fiscal_years (tenant_id, company_id, id);

-- The number of a legal document, taken inside the posting transaction. The row lock lives until commit, so a rolled-back
-- posting gives its number back and concurrent postings queue. The audit head is locked first (ADR 0055 lock order: audit
-- head, then this row, then the journal head). SECURITY DEFINER only to reach ledger_chain_lock; the tenant comes from the session.
CREATE FUNCTION atlas_next_legal_number(p_company uuid, p_doc_type text, p_prefix text, p_year uuid) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  t uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
  fy fiscal_years;
  n bigint;
BEGIN
  IF t IS NULL THEN
    RAISE EXCEPTION 'no tenant is set';
  END IF;
  SELECT * INTO fy FROM fiscal_years WHERE tenant_id = t AND company_id = p_company AND id = p_year;
  IF NOT FOUND THEN
    RAISE EXCEPTION 'unknown fiscal year for this company';
  END IF;
  IF fy.status <> 'open' THEN
    RAISE EXCEPTION 'fiscal year % is closed', fy.label;
  END IF;
  PERFORM ledger_chain_lock(t, 'audit');
  INSERT INTO document_sequences (tenant_id, company_id, doc_type, fiscal_year_id, last_value)
    VALUES (t, p_company, p_doc_type, p_year, 1)
    ON CONFLICT (tenant_id, company_id, doc_type, fiscal_year_id)
    DO UPDATE SET last_value = document_sequences.last_value + 1
    RETURNING last_value INTO n;
  RETURN p_prefix || '-' || fy.label || '-' || CASE WHEN n < 100000 THEN lpad(n::text, 6, '0') ELSE n::text END;
END $$;
REVOKE ALL ON FUNCTION atlas_next_legal_number(uuid, text, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION atlas_next_legal_number(uuid, text, text, uuid) TO atlas_app;

-- A credit note number is stored on the invoice it credits, taken when it is voided.
ALTER TABLE customer_invoices ADD COLUMN credit_note_number text CHECK (credit_note_number IS NULL OR btrim(credit_note_number) <> '');
ALTER TABLE customer_invoices ADD CONSTRAINT customer_invoices_credit_note_number_key UNIQUE (tenant_id, company_id, credit_note_number);
GRANT UPDATE (credit_note_number) ON customer_invoices TO atlas_app;

-- Numbers are assigned once: only a draft still holding its DRAFT-... placeholder may take its number, at posting. Documents that
-- were drafts before this migration keep their number (it is not a placeholder).
GRANT UPDATE (number) ON journal_entries, customer_invoices, customer_receipts, supplier_invoices, supplier_payments TO atlas_app;
CREATE FUNCTION legal_number_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.number IS DISTINCT FROM OLD.number
     AND NOT (OLD.status = 'draft' AND OLD.number LIKE 'DRAFT-%' AND NEW.status IN ('draft', 'posted')) THEN
    RAISE EXCEPTION 'the number of % is assigned once, when it is posted', TG_TABLE_NAME;
  END IF;
  RETURN NEW;
END $$;
CREATE FUNCTION credit_note_number_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.credit_note_number IS NOT NULL AND NEW.credit_note_number IS DISTINCT FROM OLD.credit_note_number THEN
    RAISE EXCEPTION 'a credit note number is never changed';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER credit_note_number_guard BEFORE UPDATE ON customer_invoices FOR EACH ROW EXECUTE FUNCTION credit_note_number_guard();
CREATE TRIGGER legal_number_guard BEFORE UPDATE ON customer_invoices FOR EACH ROW EXECUTE FUNCTION legal_number_guard();
CREATE TRIGGER legal_number_guard BEFORE UPDATE ON customer_receipts FOR EACH ROW EXECUTE FUNCTION legal_number_guard();
CREATE TRIGGER legal_number_guard BEFORE UPDATE ON supplier_invoices FOR EACH ROW EXECUTE FUNCTION legal_number_guard();
CREATE TRIGGER legal_number_guard BEFORE UPDATE ON supplier_payments FOR EACH ROW EXECUTE FUNCTION legal_number_guard();

-- 0056's guard, with one change: a draft holding its placeholder takes its number in the UPDATE that posts it (je_zchain
-- then hashes the final number). Every other column is still frozen.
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
  IF (NEW.company_id, NEW.entry_date, NEW.currency, NEW.memo, NEW.reverses_id, NEW.created_by)
       IS DISTINCT FROM (OLD.company_id, OLD.entry_date, OLD.currency, OLD.memo, OLD.reverses_id, OLD.created_by) THEN
    RAISE EXCEPTION 'a journal entry is not edited';
  END IF;
  IF NEW.number IS DISTINCT FROM OLD.number AND NOT (OLD.number LIKE 'DRAFT-%' AND NEW.status = 'posted') THEN
    RAISE EXCEPTION 'a journal entry is not edited; its number is assigned once, when it is posted';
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
