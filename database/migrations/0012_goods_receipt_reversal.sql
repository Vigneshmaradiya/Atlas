-- Reversing a goods receipt: the ledger is corrected by counter-movements, never edited.

INSERT INTO permissions (code) VALUES ('goods_receipt.reverse') ON CONFLICT DO NOTHING;

-- At most one reversal per receipt (UNIQUE); the reversal itself is history, so it is immutable.
CREATE TABLE goods_receipt_reversals (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  goods_receipt_id  uuid NOT NULL,
  reason            text NOT NULL CHECK (btrim(reason) <> '' AND length(reason) <= 500),
  reversed_by       uuid NOT NULL,
  reversed_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, goods_receipt_id),
  FOREIGN KEY (tenant_id, goods_receipt_id) REFERENCES goods_receipts (tenant_id, id),
  FOREIGN KEY (tenant_id, reversed_by) REFERENCES users (tenant_id, id)
);
CREATE TRIGGER goods_receipt_reversals_immutable BEFORE UPDATE OR DELETE ON goods_receipt_reversals
  FOR EACH ROW EXECUTE FUNCTION forbid_change();
ALTER TABLE goods_receipt_reversals ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON goods_receipt_reversals
  USING      (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON goods_receipt_reversals TO atlas_app;

-- Reversing receipts moves an order backward: received -> partially_received -> approved.
-- Cancelled and draft orders still cannot be reached this way.
CREATE OR REPLACE FUNCTION po_status_guard() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status = OLD.status THEN RETURN NEW; END IF;
  IF (OLD.status, NEW.status) IN (
       ('draft', 'approved'), ('draft', 'cancelled'),
       ('approved', 'partially_received'), ('approved', 'received'), ('approved', 'cancelled'),
       ('partially_received', 'received'),
       ('partially_received', 'approved'), ('received', 'partially_received'), ('received', 'approved')) THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'purchase order cannot go from % to %', OLD.status, NEW.status;
END $$;
