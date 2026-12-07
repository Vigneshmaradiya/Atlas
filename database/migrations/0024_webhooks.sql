-- Signed webhooks (ADR 0019). An endpoint is tenant data; a delivery is one event sent to one endpoint, with its own retry clock.
CREATE TABLE webhook_endpoints (
  id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id            uuid NOT NULL REFERENCES tenants (id),
  url                  text NOT NULL CHECK (length(url) <= 2000),
  description          text CHECK (length(description) <= 200),
  event_types          text[] NOT NULL CHECK (cardinality(event_types) > 0),
  -- Needed by the worker to sign; never returned by the API after creation or rotation.
  secret               text NOT NULL,
  active               boolean NOT NULL DEFAULT true,
  consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
  created_by           uuid NOT NULL,
  created_at           timestamptz NOT NULL DEFAULT now(),
  updated_at           timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by) REFERENCES users (tenant_id, id)
);

CREATE TABLE webhook_deliveries (
  id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id       uuid NOT NULL REFERENCES tenants (id),
  endpoint_id     uuid NOT NULL,
  event_id        uuid NOT NULL,
  event_type      text NOT NULL,
  -- The envelope exactly as sent, so a retry signs and sends the same bytes.
  payload         jsonb NOT NULL,
  status          text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'succeeded', 'failed')),
  attempts        integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  next_attempt_at timestamptz NOT NULL DEFAULT now(),
  response_status integer,
  last_error      text CHECK (length(last_error) <= 1100),
  created_at      timestamptz NOT NULL DEFAULT now(),
  delivered_at    timestamptz,
  UNIQUE (tenant_id, id),
  -- Redelivery of the same outbox event cannot make a second delivery to the same endpoint.
  UNIQUE (endpoint_id, event_id),
  FOREIGN KEY (tenant_id, endpoint_id) REFERENCES webhook_endpoints (tenant_id, id)
);
CREATE INDEX webhook_deliveries_due ON webhook_deliveries (next_attempt_at) WHERE status = 'pending';
CREATE INDEX webhook_deliveries_endpoint ON webhook_deliveries (endpoint_id, created_at DESC);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['webhook_endpoints', 'webhook_deliveries'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON webhook_endpoints, webhook_deliveries TO atlas_app;

-- The send loop spans tenants: as the worker role it may only learn WHICH deliveries are due. Each is then sent as its tenant.
GRANT SELECT (id, tenant_id, status, next_attempt_at) ON webhook_deliveries TO atlas_worker;
CREATE POLICY worker_due ON webhook_deliveries FOR SELECT TO atlas_worker USING (true);

INSERT INTO permissions (code) VALUES ('webhook.manage') ON CONFLICT DO NOTHING;
SELECT atlas_seed_standard_roles(id) FROM tenants;
