-- Custom fields on purchase order headers (ADR 0014, step 1 continued). Lines come later: they bring the line-freeze trigger.
ALTER TABLE custom_field_definitions DROP CONSTRAINT custom_field_definitions_entity_check;
ALTER TABLE custom_field_definitions ADD CONSTRAINT custom_field_definitions_entity_check
  CHECK (entity IN ('supplier', 'product', 'purchase_order'));

ALTER TABLE purchase_orders ADD COLUMN extensions jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(extensions) = 'object');

-- Values freeze with the draft stage, like the lines: only a draft's extensions can change.
CREATE FUNCTION po_extensions_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status <> 'draft' THEN
    RAISE EXCEPTION 'custom field values of a purchase order in status % cannot change', OLD.status;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER po_extensions_guard BEFORE UPDATE OF extensions ON purchase_orders
  FOR EACH ROW WHEN (OLD.extensions IS DISTINCT FROM NEW.extensions) EXECUTE FUNCTION po_extensions_guard();
