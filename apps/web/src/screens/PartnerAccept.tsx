import { useMutation, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { ok, done } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { useAuth } from '@/auth-context'
import { forgetPartnerToken, rememberPartnerToken } from '@/lib/partner-token'
import { AuthShell } from '@/screens/auth/parts'
import { Splash } from '@/shell/Gate'
import { MeProvider } from '@/shell/MeProvider'
import { useMe } from '@/shell/me'
import { OptionSelect } from '@/components/controls'

type Preview = components['schemas']['PartnerPreview']

/** The part for someone who is signed in: say plainly what accepting does, let them pick an existing record, then accept. */
function Decide({ token, p }: { token: string; p: Preview }) {
  const { me, can, loading } = useMe()
  const [choice, setChoice] = useState('')
  // The inviter is a buyer: they become one of OUR customers. The inviter is a supplier: they become one of our suppliers.
  const kind = p.inviter_is === 'buyer' ? 'customer' : 'supplier'
  const records = useQuery({ queryKey: ['partner-accept-records', kind], enabled: can('partner.write'), queryFn: async () => (kind === 'customer'
    ? (await ok(api.GET('/customers', { params: { query: { limit: 200, active: true } } }))).items
    : (await ok(api.GET('/suppliers', { params: { query: { limit: 200, active: true } } }))).items) })
  const accept = useMutation({ mutationFn: () => ok(api.POST('/partner/accept', { body: { token, party_id: choice || null } })), onSuccess: forgetPartnerToken })
  const decline = useMutation({ mutationFn: () => done(api.POST('/partner/decline', { body: { token } })), onSuccess: forgetPartnerToken })
  if (loading) return <p role="status">Loading…</p>
  if (accept.data) {
    return (
      <>
        <p role="status" className="auth-ok">Connected. <strong>{me?.tenant_name}</strong> and <strong>{p.inviter_name}</strong> are now linked on Atlas.</p>
        <Link className="btn" to={kind === 'customer' ? '/incoming-orders' : '/partners'}>{kind === 'customer' ? 'Go to incoming orders' : 'See your partners'}</Link>
      </>
    )
  }
  if (decline.isSuccess) return <p role="status">The invitation was declined. {p.inviter_name} is told.</p>
  return (
    <>
      <p><strong>{p.inviter_name}</strong> invites you to connect on Atlas as their {p.inviter_is === 'buyer' ? 'supplier' : 'customer'}.</p>
      <p>Your organisation <strong>{me?.tenant_name}</strong> will be connected to <strong>{p.inviter_name}</strong>. They will see only what you send them. You see only what they send you.</p>
      {!can('partner.write') ? <p role="alert" className="auth-error">Your role cannot accept invitations. Ask an administrator of {me?.tenant_name} to open this link.</p> : (
        <>
          <div className="auth-field">
            <label htmlFor="partner-record">Which of your records is {p.inviter_name}?</label>
            <OptionSelect label={`Which of your records is ${p.inviter_name}?`} className="w-full" value={choice} onChange={setChoice} options={[{ value: '', label: `Create a new ${kind} named ${p.inviter_name}` }, ...(records.data ?? []).map((r) => ({ value: r.id, label: `${r.name} (${r.code})` }))]} />
          </div>
          {accept.error && <p role="alert" className="auth-error">{accept.error.message}</p>}
          <button type="button" className="btn" disabled={accept.isPending} aria-busy={accept.isPending} onClick={() => accept.mutate()}>Accept as {me?.tenant_name}</button>
          <button type="button" className="auth-foot" disabled={decline.isPending} onClick={() => decline.mutate()}>No thanks, decline</button>
        </>
      )}
    </>
  )
}

/** Public page behind a partner invitation link (ADR 0026). */
export default function PartnerAccept() {
  const token = useSearchParams()[0].get('token') ?? ''
  const { user, loading } = useAuth()
  const preview = useQuery({ queryKey: ['partner-invitation', token], enabled: !!token, retry: false, queryFn: () => ok(api.GET('/partner/invitation', { params: { query: { token } } })) })
  useEffect(() => { if (token && !user && !loading) rememberPartnerToken(token) }, [token, user, loading])
  if (loading || (token && preview.isPending)) return <Splash />
  if (!token || preview.error || !preview.data) {
    return (
      <AuthShell title="Partner invitation">
        <p role="alert" className="auth-error">This invitation link is not valid. It may have been used, withdrawn or expired. Ask the sender for a new one.</p>
        <Link className="auth-foot" to="/">Back to Atlas</Link>
      </AuthShell>
    )
  }
  const p = preview.data
  const signup = `/signup?${new URLSearchParams({ ...(p.invited_as ? { org: p.invited_as } : {}), ...(p.invited_email ? { email: p.invited_email } : {}) })}`
  return (
    <AuthShell title="Connect on Atlas">
      {user ? <MeProvider><Decide token={token} p={p} /></MeProvider> : (
        <>
          <p><strong>{p.inviter_name}</strong> invites you to connect on Atlas as their {p.inviter_is === 'buyer' ? 'supplier' : 'customer'}. You will be able to {p.inviter_is === 'buyer' ? 'receive their purchase orders, confirm them, ship and invoice' : 'receive their documents'} from your own organisation.</p>
          <p>To accept, sign in to your organisation, or create one. Accepting connects <em>your</em> organisation to {p.inviter_name}; they see only what you send them.</p>
          <Link className="btn" to="/sign-in">Sign in to accept</Link>
          <Link className="auth-foot" to={signup}>Create your organisation</Link>
        </>
      )}
    </AuthShell>
  )
}
