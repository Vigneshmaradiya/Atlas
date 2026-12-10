-- More import entities and exports (ADR 0040).
-- The import history accepts the new entities. Constraint names are the ones Postgres generated for 0036.
ALTER TABLE imports DROP CONSTRAINT imports_entity_check;
ALTER TABLE imports ADD CONSTRAINT imports_entity_check CHECK (entity IN (
  'suppliers', 'products', 'customers', 'unit-conversions',
  'accounts', 'cost-centres', 'opening-stock', 'boms', 'opening-balances'));

-- Opening stock is an ordinary ledger movement of its own type, with an optional unit cost for later valuation.
ALTER TABLE stock_movements DROP CONSTRAINT stock_movements_movement_type_check;
ALTER TABLE stock_movements ADD CONSTRAINT stock_movements_movement_type_check
  CHECK (movement_type IN ('receipt', 'reversal', 'adjustment', 'transfer', 'issue', 'opening'));
ALTER TABLE stock_movements ADD COLUMN unit_cost numeric(18, 4) CHECK (unit_cost >= 0);
