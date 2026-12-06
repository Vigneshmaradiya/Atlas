-- 1. Segregation of duties: nobody approves an order they created. NOT VALID checks new and
--    updated rows without re-validating rows that already exist.
ALTER TABLE purchase_orders
  ADD CONSTRAINT po_approver_not_creator CHECK (approved_by IS NULL OR approved_by <> created_by) NOT VALID;

-- 2. Explicit unit conversions: 1 `from` unit = `factor` `to` units (e.g. 1 BOX = 12 PCS).
--    Direct pairs only, no chaining: conversions are rarely transitive in practice.
CREATE TABLE unit_conversions (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  from_uom_id uuid NOT NULL,
  to_uom_id   uuid NOT NULL,
  factor      numeric(18, 6) NOT NULL CHECK (factor > 0),
  CHECK (from_uom_id <> to_uom_id),
  UNIQUE (tenant_id, from_uom_id, to_uom_id),
  FOREIGN KEY (tenant_id, from_uom_id) REFERENCES units_of_measure (tenant_id, id),
  FOREIGN KEY (tenant_id, to_uom_id) REFERENCES units_of_measure (tenant_id, id)
);
ALTER TABLE unit_conversions ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON unit_conversions
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON unit_conversions TO atlas_app;

-- 3. Order lines: a tax rate per line, and the unit the line is ordered in. Stock and receipts
--    are always in the product's base unit: base_quantity = quantity x uom_factor (the factor is
--    copied onto the line, so later changes to a conversion never rewrite old orders).
ALTER TABLE purchase_order_lines DISABLE TRIGGER po_lines_guard; -- backfill touches frozen lines
ALTER TABLE purchase_order_lines
  ADD COLUMN tax_rate numeric(5, 2) NOT NULL DEFAULT 0 CHECK (tax_rate >= 0 AND tax_rate <= 100),
  ADD COLUMN uom_id uuid,
  ADD COLUMN uom_factor numeric(18, 6) NOT NULL DEFAULT 1 CHECK (uom_factor > 0),
  ADD COLUMN base_quantity numeric(18, 4);
-- A generated column cannot read another generated column, so tax is computed from the inputs.
ALTER TABLE purchase_order_lines
  ADD COLUMN tax_amount numeric(18, 2)
  GENERATED ALWAYS AS (round(round(quantity * unit_price, 2) * tax_rate / 100, 2)) STORED;
UPDATE purchase_order_lines l SET uom_id = p.uom_id, base_quantity = l.quantity
  FROM products p WHERE p.tenant_id = l.tenant_id AND p.id = l.product_id;
ALTER TABLE purchase_order_lines
  ALTER COLUMN uom_id SET NOT NULL,
  ALTER COLUMN base_quantity SET NOT NULL,
  ADD CHECK (base_quantity > 0),
  ADD FOREIGN KEY (tenant_id, uom_id) REFERENCES units_of_measure (tenant_id, id);

-- The over-receipt guard now counts in base units.
DO $$ DECLARE c text; BEGIN
  FOR c IN SELECT conname FROM pg_constraint
           WHERE conrelid = 'purchase_order_lines'::regclass AND contype = 'c'
             AND pg_get_constraintdef(oid) LIKE '%received_quantity <= quantity%'
  LOOP
    EXECUTE format('ALTER TABLE purchase_order_lines DROP CONSTRAINT %I', c);
  END LOOP;
END $$;
ALTER TABLE purchase_order_lines
  ADD CONSTRAINT received_within_ordered CHECK (received_quantity >= 0 AND received_quantity <= base_quantity);
ALTER TABLE purchase_order_lines ENABLE TRIGGER po_lines_guard;

CREATE OR REPLACE FUNCTION po_lines_guard() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE st text;
BEGIN
  SELECT status INTO st FROM purchase_orders
   WHERE id = CASE WHEN TG_OP = 'DELETE' THEN OLD.purchase_order_id ELSE NEW.purchase_order_id END;
  IF st = 'draft' THEN
    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
  END IF;
  -- Generated columns (line_total, tax_amount) are computed after BEFORE triggers, so they are
  -- left out of the comparison along with received_quantity.
  IF TG_OP = 'UPDATE'
     AND to_jsonb(NEW) - 'received_quantity' - 'line_total' - 'tax_amount'
       = to_jsonb(OLD) - 'received_quantity' - 'line_total' - 'tax_amount' THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'lines of a % purchase order are frozen', st;
END $$;
