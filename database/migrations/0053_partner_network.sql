-- Partner network (ADR 0052): company-to-company links and a small document exchange between organisations.
-- Tenant isolation stays absolute. The only cross-tenant paths are the SECURITY DEFINER functions below (narrow, fixed
-- search_path, the tenant is taken from app.tenant_id and never from a parameter) and partner_messages, whose RLS shows a row
-- only to its sender and its recipient.

ALTER TABLE notifications DROP CONSTRAINT notifications_kind_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_kind_check CHECK (kind IN ('approval_requested', 'document_approved',
  'document_rejected', 'low_stock', 'production_shortage', 'invoice_due', 'invoice_overdue', 'partner_event'));

INSERT INTO permissions (code) VALUES ('partner.read'), ('partner.write'), ('partner_message.send') ON CONFLICT DO NOTHING;

-- One row per organisation per relationship; the two rows share link_key. 'outgoing' = this organisation sent the invitation.
CREATE TABLE partner_links (
  id                     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id              uuid NOT NULL REFERENCES tenants (id),
  link_key               uuid NOT NULL,
  direction              text NOT NULL CHECK (direction IN ('outgoing', 'incoming')),
  -- What the OTHER organisation is to me: a supplier of mine or a customer of mine.
  local_kind             text NOT NULL CHECK (local_kind IN ('supplier', 'customer')),
  supplier_id            uuid,
  customer_id            uuid,
  counterparty_tenant_id uuid REFERENCES tenants (id),
  -- The organisation's name at the time of connecting (a copy: nothing reads the other tenant live).
  counterparty_name      text CHECK (length(counterparty_name) <= 200),
  counterparty_email     text CHECK (length(counterparty_email) <= 254),
  token_hash             text UNIQUE CHECK (length(token_hash) = 64),
  status                 text NOT NULL CHECK (status IN ('invited', 'active', 'declined', 'revoked', 'expired')),
  invited_by             uuid,
  accepted_by            uuid,
  created_at             timestamptz NOT NULL DEFAULT now(),
  accepted_at            timestamptz,
  expires_at             timestamptz,
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, link_key),
  -- At most one outgoing and one incoming row per link_key anywhere, so a key can never name a third organisation's row.
  UNIQUE (link_key, direction),
  CHECK ((local_kind = 'supplier' AND supplier_id IS NOT NULL AND customer_id IS NULL)
      OR (local_kind = 'customer' AND customer_id IS NOT NULL AND supplier_id IS NULL)),
  CHECK (status <> 'active' OR (counterparty_tenant_id IS NOT NULL AND token_hash IS NULL)),
  CHECK (counterparty_tenant_id IS NULL OR counterparty_tenant_id <> tenant_id),
  FOREIGN KEY (tenant_id, supplier_id) REFERENCES suppliers (tenant_id, id),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, invited_by) REFERENCES users (tenant_id, id),
  FOREIGN KEY (tenant_id, accepted_by) REFERENCES users (tenant_id, id)
);
-- A local party has at most one open or active link; one active link per organisation and direction of trade.
CREATE UNIQUE INDEX partner_links_one_per_supplier ON partner_links (tenant_id, supplier_id) WHERE status IN ('invited', 'active');
CREATE UNIQUE INDEX partner_links_one_per_customer ON partner_links (tenant_id, customer_id) WHERE status IN ('invited', 'active');
CREATE UNIQUE INDEX partner_links_one_active ON partner_links (tenant_id, counterparty_tenant_id, local_kind) WHERE status = 'active';
ALTER TABLE partner_links ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_select ON partner_links FOR SELECT USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
-- The application may only start (or renew) an invitation. Activating, revoking and declining happen in the functions below.
CREATE POLICY tenant_invite ON partner_links FOR INSERT WITH CHECK (
  tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
  AND direction = 'outgoing' AND status = 'invited' AND counterparty_tenant_id IS NULL AND token_hash IS NOT NULL);
CREATE POLICY tenant_renew ON partner_links FOR UPDATE
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid AND status = 'invited' AND direction = 'outgoing')
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid AND status = 'invited');
GRANT SELECT, INSERT ON partner_links TO atlas_app;
GRANT UPDATE (token_hash, expires_at, counterparty_email, invited_by, created_at) ON partner_links TO atlas_app;

-- Append-only exchange table; both organisations read the rows they are part of.
CREATE TABLE partner_messages (
  id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  link_key            uuid NOT NULL,
  sender_tenant_id    uuid NOT NULL REFERENCES tenants (id),
  recipient_tenant_id uuid NOT NULL REFERENCES tenants (id),
  kind                text NOT NULL CHECK (kind IN ('purchase_order', 'order_confirmation', 'ship_notice', 'invoice')),
  schema_version      integer NOT NULL DEFAULT 1 CHECK (schema_version >= 1),
  payload             jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object' AND pg_column_size(payload) <= 262144),
  -- The sender's own document (purchase order, incoming order) and its number.
  sender_doc_id       uuid NOT NULL,
  sender_doc_number   text CHECK (length(sender_doc_number) <= 60),
  dedupe_key          text NOT NULL CHECK (btrim(dedupe_key) <> '' AND length(dedupe_key) <= 200),
  -- The wall clock, not the transaction start: messages sent in one transaction keep their order.
  created_at          timestamptz NOT NULL DEFAULT clock_timestamp(),
  CHECK (sender_tenant_id <> recipient_tenant_id),
  UNIQUE (sender_tenant_id, dedupe_key)
);
CREATE INDEX partner_messages_recipient ON partner_messages (recipient_tenant_id, created_at);
ALTER TABLE partner_messages ENABLE ROW LEVEL SECURITY;
CREATE POLICY parties_read ON partner_messages FOR SELECT USING (
  NULLIF(current_setting('app.tenant_id', true), '')::uuid IN (sender_tenant_id, recipient_tenant_id));
-- Insert only as sender, only to the counterparty named by the sender's OWN active link, and the document kind must suit the
-- sender's side of the trade (a purchase order only from a buyer, the other three only from a supplier).
CREATE POLICY sender_insert ON partner_messages FOR INSERT WITH CHECK (
  sender_tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid
  AND EXISTS (SELECT 1 FROM partner_links l
              WHERE l.tenant_id = partner_messages.sender_tenant_id AND l.link_key = partner_messages.link_key
                AND l.status = 'active' AND l.counterparty_tenant_id = partner_messages.recipient_tenant_id
                AND l.local_kind = CASE partner_messages.kind WHEN 'purchase_order' THEN 'supplier' ELSE 'customer' END));
GRANT SELECT, INSERT ON partner_messages TO atlas_app;

-- The recipient's own record of what it did with a message (consumed once).
CREATE TABLE partner_inbox (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id    uuid NOT NULL REFERENCES tenants (id),
  message_id   uuid NOT NULL REFERENCES partner_messages (id),
  status       text NOT NULL CHECK (status IN ('processed', 'rejected')),
  local_kind   text CHECK (local_kind IN ('incoming_order', 'purchase_order_event', 'supplier_invoice')),
  local_id     uuid,
  note         text CHECK (length(note) <= 500),
  processed_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, message_id)
);
ALTER TABLE partner_inbox ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON partner_inbox
  USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
  WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid);
GRANT SELECT, INSERT ON partner_inbox TO atlas_app;

-- Supplier side: a purchase order received from a customer organisation.
CREATE TABLE incoming_orders (
  id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id        uuid NOT NULL REFERENCES tenants (id),
  link_key         uuid NOT NULL,
  message_id       uuid NOT NULL REFERENCES partner_messages (id),
  customer_id      uuid NOT NULL,
  buyer_po_id      uuid NOT NULL,
  buyer_po_number  text NOT NULL CHECK (length(buyer_po_number) <= 60),
  currency         text NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
  requested_date   date,
  notes            text CHECK (length(notes) <= 1000),
  status           text NOT NULL DEFAULT 'received' CHECK (status IN ('received', 'confirmed', 'rejected')),
  reject_reason    text CHECK (length(reject_reason) <= 500),
  decided_by       uuid,
  decided_at       timestamptz,
  shipped_at       timestamptz,
  invoiced_at      timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, message_id),
  FOREIGN KEY (tenant_id, customer_id) REFERENCES customers (tenant_id, id),
  FOREIGN KEY (tenant_id, decided_by) REFERENCES users (tenant_id, id)
);
CREATE INDEX incoming_orders_status ON incoming_orders (tenant_id, status, created_at DESC);
CREATE TABLE incoming_order_lines (
  id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id          uuid NOT NULL REFERENCES tenants (id),
  incoming_order_id  uuid NOT NULL,
  line_no            integer NOT NULL CHECK (line_no > 0),
  sku                text NOT NULL CHECK (length(sku) <= 60),
  description        text NOT NULL CHECK (length(description) <= 200),
  unit               text NOT NULL CHECK (length(unit) <= 20),
  quantity           numeric(18, 4) NOT NULL CHECK (quantity > 0),
  unit_price         numeric(18, 4) NOT NULL CHECK (unit_price >= 0),
  confirmed_quantity numeric(18, 4) CHECK (confirmed_quantity >= 0),
  confirmed_date     date,
  UNIQUE (tenant_id, id),
  UNIQUE (incoming_order_id, line_no),
  FOREIGN KEY (tenant_id, incoming_order_id) REFERENCES incoming_orders (tenant_id, id)
);

-- Buyer side: that we sent the order, and what the supplier has told us about it.
CREATE TABLE purchase_order_partner_events (
  id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  tenant_id         uuid NOT NULL REFERENCES tenants (id),
  purchase_order_id uuid NOT NULL,
  kind              text NOT NULL CHECK (kind IN ('sent', 'confirmed', 'rejected', 'shipped', 'invoiced')),
  message_id        uuid REFERENCES partner_messages (id),
  detail            jsonb NOT NULL DEFAULT '{}',
  occurred_at       timestamptz NOT NULL DEFAULT now(),
  UNIQUE (tenant_id, id),
  UNIQUE (tenant_id, message_id),
  FOREIGN KEY (tenant_id, purchase_order_id) REFERENCES purchase_orders (tenant_id, id)
);
CREATE INDEX po_partner_events_po ON purchase_order_partner_events (tenant_id, purchase_order_id, occurred_at);

DO $$ DECLARE t text; BEGIN
  FOREACH t IN ARRAY ARRAY['incoming_orders', 'incoming_order_lines', 'purchase_order_partner_events'] LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format($p$CREATE POLICY tenant_isolation ON %I
      USING (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)
      WITH CHECK (tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid)$p$, t);
  END LOOP;
END $$;
GRANT SELECT, INSERT, UPDATE ON incoming_orders, incoming_order_lines TO atlas_app;
GRANT SELECT, INSERT ON purchase_order_partner_events TO atlas_app;

-- ---- The cross-tenant functions. Error codes: PA001 invitation not valid (unknown, used, revoked, declined: one answer),
-- PA002 expired, PA003 your own organisation, PA004 no such link.

-- Tells every active user with partner.write in another organisation. Internal: not callable by the application role.
CREATE FUNCTION partner_notify_holders(p_tenant uuid, p_title text, p_body text, p_link text, p_source uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
  INSERT INTO public.notifications (tenant_id, user_id, kind, title, body, link, source_type, source_id)
  SELECT DISTINCT p_tenant, u.id, 'partner_event', p_title, p_body, p_link, 'partner_link', p_source
  FROM public.users u
  JOIN public.user_roles ur ON ur.tenant_id = u.tenant_id AND ur.user_id = u.id
  JOIN public.role_permissions rp ON rp.tenant_id = ur.tenant_id AND rp.role_id = ur.role_id
  WHERE u.tenant_id = p_tenant AND u.active AND rp.permission_code = 'partner.write'
$$;
REVOKE ALL ON FUNCTION partner_notify_holders(uuid, text, text, text, uuid) FROM PUBLIC;

-- What an invitation says, for the accept page. One row for a valid open invitation, none otherwise (the same for every bad token).
CREATE FUNCTION partner_invitation_preview(p_hash text)
RETURNS TABLE (inviter_name text, inviter_is text, invited_email text, invited_as text, expires_at timestamptz)
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
  -- invited_as: the name the inviter has for the invited organisation (to pre-fill its sign-up). Meant for that organisation.
  SELECT t.name, CASE l.local_kind WHEN 'supplier' THEN 'buyer' ELSE 'supplier' END, l.counterparty_email,
         COALESCE(s.name, c.name), l.expires_at
  FROM public.partner_links l JOIN public.tenants t ON t.id = l.tenant_id
  LEFT JOIN public.suppliers s ON s.tenant_id = l.tenant_id AND s.id = l.supplier_id
  LEFT JOIN public.customers c ON c.tenant_id = l.tenant_id AND c.id = l.customer_id
  WHERE l.token_hash = p_hash AND l.status = 'invited' AND l.direction = 'outgoing' AND l.expires_at > now()
$$;
REVOKE ALL ON FUNCTION partner_invitation_preview(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION partner_invitation_preview(text) TO atlas_app;

-- Accept an invitation as the organisation of the current transaction, linking the local party p_party (a customer when the
-- inviter is a buyer, a supplier when the inviter is a supplier). Single use: the token hash is cleared.
CREATE FUNCTION partner_accept(p_hash text, p_party uuid, p_user uuid)
RETURNS TABLE (link_id uuid, link_key uuid, inviter_name text, inviter_is text, my_kind text)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
  me uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
  l public.partner_links%ROWTYPE;
  mine public.partner_links%ROWTYPE;
  my_name text;
  their_name text;
  kind text;
BEGIN
  IF me IS NULL THEN RAISE EXCEPTION 'no organisation' USING ERRCODE = '42501'; END IF;
  SELECT * INTO l FROM public.partner_links WHERE token_hash = p_hash AND status = 'invited' AND direction = 'outgoing' FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'invitation not valid' USING ERRCODE = 'PA001'; END IF;
  IF l.expires_at <= now() THEN RAISE EXCEPTION 'invitation expired' USING ERRCODE = 'PA002'; END IF;
  IF l.tenant_id = me THEN RAISE EXCEPTION 'own organisation' USING ERRCODE = 'PA003'; END IF;
  kind := CASE l.local_kind WHEN 'supplier' THEN 'customer' ELSE 'supplier' END;
  SELECT name INTO my_name FROM public.tenants WHERE id = me;
  SELECT name INTO their_name FROM public.tenants WHERE id = l.tenant_id;
  -- The composite foreign keys make sure p_party belongs to this organisation.
  INSERT INTO public.partner_links (tenant_id, link_key, direction, local_kind, supplier_id, customer_id, counterparty_tenant_id,
                                    counterparty_name, status, accepted_by, accepted_at)
  VALUES (me, l.link_key, 'incoming', kind, CASE WHEN kind = 'supplier' THEN p_party END, CASE WHEN kind = 'customer' THEN p_party END,
          l.tenant_id, their_name, 'active', p_user, now())
  RETURNING * INTO mine;
  UPDATE public.partner_links SET status = 'active', counterparty_tenant_id = me, counterparty_name = my_name,
         token_hash = NULL, accepted_at = now() WHERE id = l.id;
  INSERT INTO public.audit_logs (tenant_id, actor_user_id, action, entity_type, entity_id, metadata, actor_kind)
  VALUES (l.tenant_id, NULL, 'partner.link_accepted', 'partner_link', l.id,
          jsonb_build_object('counterparty', my_name), 'system');
  PERFORM public.partner_notify_holders(l.tenant_id, my_name || ' accepted your invitation',
          'You are now connected with ' || my_name || '.', '/partners', l.id);
  RETURN QUERY SELECT mine.id, l.link_key, their_name, CASE l.local_kind WHEN 'supplier' THEN 'buyer' ELSE 'supplier' END, kind;
END $$;
REVOKE ALL ON FUNCTION partner_accept(text, uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION partner_accept(text, uuid, uuid) TO atlas_app;

-- Say no to an invitation. Whoever holds the token may; it only closes that one invitation.
CREATE FUNCTION partner_decline(p_hash text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE l public.partner_links%ROWTYPE;
BEGIN
  UPDATE public.partner_links SET status = 'declined', token_hash = NULL
  WHERE token_hash = p_hash AND status = 'invited' AND direction = 'outgoing' RETURNING * INTO l;
  IF NOT FOUND THEN RETURN false; END IF;
  INSERT INTO public.audit_logs (tenant_id, actor_user_id, action, entity_type, entity_id, metadata, actor_kind)
  VALUES (l.tenant_id, NULL, 'partner.invitation_declined', 'partner_link', l.id, '{}', 'system');
  PERFORM public.partner_notify_holders(l.tenant_id, 'An invitation was declined',
          'Your invitation to ' || coalesce(l.counterparty_email, 'a partner') || ' was declined.', '/partners', l.id);
  RETURN true;
END $$;
REVOKE ALL ON FUNCTION partner_decline(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION partner_decline(text) TO atlas_app;

-- Revoke a link the current organisation is part of; both rows close. The caller's own audit entry is written by the API in the
-- same transaction (with the request id); this function audits and notifies only the other organisation.
CREATE FUNCTION partner_revoke(p_link_key uuid) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
  me uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
  mine public.partner_links%ROWTYPE;
  other public.partner_links%ROWTYPE;
  my_name text;
BEGIN
  IF me IS NULL THEN RAISE EXCEPTION 'no organisation' USING ERRCODE = '42501'; END IF;
  SELECT * INTO mine FROM public.partner_links WHERE tenant_id = me AND link_key = p_link_key AND status IN ('invited', 'active') FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'no such link' USING ERRCODE = 'PA004'; END IF;
  UPDATE public.partner_links SET status = 'revoked', token_hash = NULL WHERE id = mine.id;
  IF mine.counterparty_tenant_id IS NOT NULL THEN
    SELECT * INTO other FROM public.partner_links
    WHERE link_key = p_link_key AND tenant_id = mine.counterparty_tenant_id AND status IN ('invited', 'active') FOR UPDATE;
    IF FOUND THEN
      SELECT name INTO my_name FROM public.tenants WHERE id = me;
      UPDATE public.partner_links SET status = 'revoked', token_hash = NULL WHERE id = other.id;
      INSERT INTO public.audit_logs (tenant_id, actor_user_id, action, entity_type, entity_id, metadata, actor_kind)
      VALUES (other.tenant_id, NULL, 'partner.link_revoked_by_counterparty', 'partner_link', other.id,
              jsonb_build_object('counterparty', my_name), 'system');
      PERFORM public.partner_notify_holders(other.tenant_id, my_name || ' ended the connection',
              'The connection with ' || my_name || ' was revoked. Nothing more can be sent between you.', '/partners', other.id);
    END IF;
  END IF;
END $$;
REVOKE ALL ON FUNCTION partner_revoke(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION partner_revoke(uuid) TO atlas_app;

-- Standard roles: the same seed as 0051 (every grant kept) plus the partner permissions. partner.read arrives through @read.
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
    'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write']),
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
       OR ('@read' = ANY (r.grants) AND p.code LIKE '%.read' AND p.code NOT IN ('user.read', 'role.read'))
    ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
SELECT atlas_seed_standard_roles(id) FROM tenants;
