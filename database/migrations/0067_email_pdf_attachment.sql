-- The PDF of a document e-mailed from Atlas (ADR 0041), kept with the message exactly as it was generated when the mail was
-- queued, and a heartbeat of the worker so the screens can say when nothing is sending.

-- Append-only like the message it belongs to: a sent e-mail shows the document as it was then, whatever happens to it later.
CREATE TABLE email_attachments (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  message_id   uuid NOT NULL,
  -- Letters, digits, dot, dash and underscore only, so no header can be forged through it.
  file_name    text NOT NULL CHECK (file_name ~ '^[A-Za-z0-9._-]{1,120}$'),
  content_type text NOT NULL CHECK (content_type = 'application/pdf'),
  size_bytes   integer NOT NULL CHECK (size_bytes BETWEEN 1 AND 5242880),
  bytes        bytea NOT NULL CHECK (octet_length(bytes) = size_bytes),
  created_at   timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, message_id),
  FOREIGN KEY (tenant_id, message_id) REFERENCES email_messages (tenant_id, id)
);
ALTER TABLE email_attachments ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON email_attachments
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON email_attachments TO atlas_app;

-- One row for the whole installation (not tenant data): when a worker last looked for work. The only thing it tells one
-- organisation about another is that a worker ran at that time.
CREATE TABLE worker_heartbeat (
  id            boolean PRIMARY KEY DEFAULT true CHECK (id),
  last_drain_at timestamptz NOT NULL DEFAULT now()
);
GRANT SELECT ON worker_heartbeat TO atlas_app;
GRANT SELECT, INSERT, UPDATE ON worker_heartbeat TO atlas_worker;
