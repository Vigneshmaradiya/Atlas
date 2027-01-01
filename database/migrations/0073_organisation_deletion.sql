-- Organisation deletion (ADR 0046): a soft delete. Nothing is removed from ledgers or the audit log; the organisation becomes unreachable.
-- atlas:contract-ok adds a nullable column with no default (instant) and a function.
ALTER TABLE tenants ADD COLUMN deleted_at timestamptz;

CREATE FUNCTION organisation_delete() RETURNS void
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
  DELETE FROM public.tenant_domains WHERE tenant_id = me;
  DELETE FROM public.join_requests WHERE tenant_id = me AND status = 'pending';
  UPDATE public.tenants SET deleted_at = now() WHERE id = me;
END $$;
REVOKE ALL ON FUNCTION organisation_delete() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION organisation_delete() TO atlas_app;
