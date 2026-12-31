-- Follow-up to 0073 (ADR 0046): background work must skip a deleted organisation.
-- atlas:contract-ok a column grant and a replaced function, no table rewrite.
GRANT SELECT (deleted_at) ON tenants TO atlas_worker;

-- Same as 0073, plus: webhook endpoints are switched off (their pending deliveries then fail as "endpoint disabled") and events not yet
-- published are marked published, so no queued webhook or e-mail work for the organisation runs after deletion.
CREATE OR REPLACE FUNCTION organisation_delete() RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
  me uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
  k uuid;
BEGIN
  IF me IS NULL THEN RAISE EXCEPTION 'no organisation' USING ERRCODE = '42501'; END IF;
  PERFORM 1 FROM public.tenants WHERE id = me AND deleted_at IS NULL FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'no such organisation' USING ERRCODE = 'PA004'; END IF;
  FOR k IN SELECT link_key FROM public.partner_links WHERE tenant_id = me AND status IN ('invited', 'active') LOOP
    PERFORM public.partner_revoke(k);
  END LOOP;
  UPDATE public.auth_sessions SET revoked_at = now(), revoked_reason = 'deactivated' WHERE tenant_id = me AND revoked_at IS NULL;
  UPDATE public.webhook_endpoints SET active = false WHERE tenant_id = me AND active;
  UPDATE public.outbox_events SET published_at = now() WHERE tenant_id = me AND published_at IS NULL;
  DELETE FROM public.tenant_domains WHERE tenant_id = me;
  DELETE FROM public.join_requests WHERE tenant_id = me AND status = 'pending';
  UPDATE public.tenants SET deleted_at = now() WHERE id = me;
END $$;
