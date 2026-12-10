-- Notifications centre (ADR 0039): one row per recipient. Rows are written by domain code in the same transaction as the
-- event they describe, and are only ever read or marked read by their own recipient (enforced in Rust, not by RLS).
CREATE TABLE notifications (
  id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id   uuid NOT NULL REFERENCES tenants (id),
  user_id     uuid NOT NULL,
  kind        text NOT NULL CHECK (kind IN ('approval_requested', 'document_approved', 'document_rejected', 'low_stock', 'production_shortage', 'invoice_due', 'invoice_overdue')),
  title       text NOT NULL CHECK (btrim(title) <> '' AND length(title) <= 200),
  body        text NOT NULL DEFAULT '' CHECK (length(body) <= 500),
  link        text CHECK (link ~ '^/' AND length(link) <= 300),
  source_type text,
  source_id   uuid,
  -- Set by time-based sweeps so that running them again does not repeat a notification.
  dedupe_key  text CHECK (length(dedupe_key) <= 200),
  read_at     timestamptz,
  created_at  timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, user_id) REFERENCES users (tenant_id, id)
);
CREATE INDEX notifications_inbox ON notifications (tenant_id, user_id, created_at DESC);
CREATE INDEX notifications_unread ON notifications (tenant_id, user_id) WHERE read_at IS NULL;
CREATE UNIQUE INDEX notifications_dedupe ON notifications (tenant_id, user_id, dedupe_key) WHERE dedupe_key IS NOT NULL;

ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON notifications
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- No DELETE: the only change after creation is being read.
GRANT SELECT, INSERT ON notifications TO atlas_app;
GRANT UPDATE (read_at) ON notifications TO atlas_app;

-- The overdue-invoice sweep in the worker must know WHICH organisations exist; it then works inside each as that tenant.
GRANT SELECT (id) ON tenants TO atlas_worker;
CREATE POLICY worker_sweep ON tenants FOR SELECT TO atlas_worker USING (true);
