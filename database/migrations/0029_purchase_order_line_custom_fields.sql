-- Custom fields on purchase order lines (ADR 0014, last step). The existing po_lines_guard compares the whole row, so a
-- non-draft order's line values are frozen without a new trigger.
ALTER TABLE custom_field_definitions DROP CONSTRAINT custom_field_definitions_entity_check;
ALTER TABLE custom_field_definitions ADD CONSTRAINT custom_field_definitions_entity_check
  CHECK (entity IN ('supplier', 'product', 'purchase_order', 'purchase_order_line'));

ALTER TABLE purchase_order_lines ADD COLUMN extensions jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(extensions) = 'object');
