-- E-mail this document (ADR 0039): the organisation's own SMTP account, a queue of messages, and an append-only record of every
-- delivery attempt. Delivery runs in the worker through the outbox.

-- One row per organisation. The password is write-only for the API (never returned); it is stored as typed because the worker
-- needs it to log in, the same trade-off as webhook secrets (ADR 0011). See ADR 0039.
CREATE TABLE email_settings (
  tenant_id         uuid PRIMARY KEY REFERENCES tenants (id),
  enabled           boolean NOT NULL DEFAULT false,
  host              text NOT NULL DEFAULT '' CHECK (length(host) <= 253 AND host ~ '^[A-Za-z0-9.:-]*$'),
  port              integer NOT NULL DEFAULT 587 CHECK (port BETWEEN 1 AND 65535),
  security          text NOT NULL DEFAULT 'starttls' CHECK (security IN ('starttls', 'tls', 'none')),
  username          text CHECK (length(username) <= 254),
  password          text CHECK (length(password) <= 256),
  from_name         text CHECK (length(from_name) <= 100 AND from_name !~ '[[:cntrl:]]'),
  from_address      text NOT NULL DEFAULT '' CHECK (length(from_address) <= 254 AND from_address !~ '[[:cntrl:][:space:]]'),
  reply_to          text CHECK (length(reply_to) <= 254 AND reply_to !~ '[[:cntrl:][:space:]]'),
  user_hourly_limit integer NOT NULL DEFAULT 20 CHECK (user_hourly_limit BETWEEN 1 AND 1000),
  updated_by        uuid,
  updated_at        timestamptz NOT NULL DEFAULT now(),
  -- Unencrypted mail is only for a server on this machine (development and tests).
  CHECK (security <> 'none' OR host IN ('localhost', '127.0.0.1', '::1')),
  FOREIGN KEY (tenant_id, updated_by) REFERENCES users (tenant_id, id)
);

-- A message to send. Never updated: what happened to it is in email_attempts. The body is exactly what is sent.
CREATE TABLE email_messages (
  id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id           uuid NOT NULL REFERENCES tenants (id),
  purchase_order_id   uuid,
  quotation_id        uuid,
  sales_order_id      uuid,
  customer_invoice_id uuid,
  doc_number          text NOT NULL CHECK (length(doc_number) <= 60),
  to_addresses        text[] NOT NULL CHECK (cardinality(to_addresses) BETWEEN 1 AND 5),
  cc_addresses        text[] NOT NULL DEFAULT '{}' CHECK (cardinality(cc_addresses) <= 5),
  subject             text NOT NULL CHECK (length(subject) BETWEEN 1 AND 200 AND subject !~ '[[:cntrl:]]'),
  body                text NOT NULL CHECK (length(body) <= 30000),
  created_by          uuid NOT NULL,
  created_at          timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  CHECK (num_nonnulls(purchase_order_id, quotation_id, sales_order_id, customer_invoice_id) = 1),
  -- No address may carry a line break or space, so no header can be forged through it.
  CHECK (array_to_string(to_addresses || cc_addresses, '') !~ '[[:cntrl:][:space:]]'),
  FOREIGN KEY (tenant_id, purchase_order_id)   REFERENCES purchase_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, quotation_id)        REFERENCES quotations (tenant_id, id),
  FOREIGN KEY (tenant_id, sales_order_id)      REFERENCES sales_orders (tenant_id, id),
  FOREIGN KEY (tenant_id, customer_invoice_id) REFERENCES customer_invoices (tenant_id, id),
  FOREIGN KEY (tenant_id, created_by)          REFERENCES users (tenant_id, id)
);
CREATE INDEX email_messages_log ON email_messages (tenant_id, created_at DESC);
CREATE INDEX email_messages_user ON email_messages (tenant_id, created_by, created_at DESC);

-- One row per try. `final` ends the retries: the mail was refused for good, or the last allowed try failed.
CREATE TABLE email_attempts (
  id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id  uuid NOT NULL REFERENCES tenants (id),
  message_id uuid NOT NULL,
  attempt_no integer NOT NULL CHECK (attempt_no >= 1),
  outcome    text NOT NULL CHECK (outcome IN ('sent', 'failed')),
  final      boolean NOT NULL DEFAULT false CHECK (outcome = 'failed' OR NOT final),
  error      text CHECK (length(error) <= 500),
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, message_id, attempt_no),
  FOREIGN KEY (tenant_id, message_id) REFERENCES email_messages (tenant_id, id)
);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['email_settings', 'email_messages', 'email_attempts'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON email_settings TO atlas_app;
GRANT SELECT, INSERT ON email_messages, email_attempts TO atlas_app;

-- A failed outbox event can wait before its next try (see atlas_reliability::drain_after).
ALTER TABLE outbox_events ADD COLUMN available_at timestamptz NOT NULL DEFAULT now();
GRANT UPDATE (available_at) ON outbox_events TO atlas_worker;

INSERT INTO permissions (code) VALUES ('email.manage'), ('email.send') ON CONFLICT DO NOTHING;
-- email.send goes to every role that can read one of the documents that can be mailed (custom roles included).
INSERT INTO role_permissions (tenant_id, role_id, permission_code)
SELECT DISTINCT tenant_id, role_id, 'email.send' FROM role_permissions
 WHERE permission_code IN ('purchase_order.read', 'quotation.read', 'sales_order.read', 'customer_invoice.read')
ON CONFLICT DO NOTHING;

-- Same seed as 0059; the only change is that '@read' roles also get email.send.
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
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write', 'audit.read', 'currency.write']),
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
       OR ('@read' = ANY (r.grants) AND p.code = 'email.send')
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
SELECT atlas_seed_standard_roles(id) FROM tenants;
