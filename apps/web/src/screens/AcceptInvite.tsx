import { useMutation, useQuery } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { Link, useSearchParams } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth-context'
import { AuthShell, Field, PasswordField, POLICY_HINT } from '@/screens/auth/parts'

/** Public page behind an invitation link: confirm who it is for, choose a name and (with Atlas's own sign-in) a password.
 * With Keycloak there is no password to choose: a one-time password is shown instead. */
export default function AcceptInvite() {
  const token = useSearchParams()[0].get('token') ?? ''
  const { mode } = useAuth()
  const native = mode === 'native'
  const [name, setName] = useState('')
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [mismatch, setMismatch] = useState(false)
  const preview = useQuery({ queryKey: ['invitation', token], enabled: !!token, retry: false, queryFn: () => ok(api.GET('/invitations/lookup', { params: { query: { token } } })) })
  const accept = useMutation({ mutationFn: () => ok(api.POST('/invitations/accept', { body: { token, display_name: name, password: native ? password : undefined } })) })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    if (native && password !== confirm) { setMismatch(true); return }
    setMismatch(false)
    accept.mutate()
  }
  const bad = !token || preview.error
  return (
    <AuthShell title="Join your team on Atlas">
      {bad && <p role="alert" className="auth-error">This invitation link is not valid. It may have expired, been revoked or already been used. Ask your administrator for a new one.</p>}
      {preview.data && !accept.data && mode && (
        <form onSubmit={submit}>
          <p><strong>{preview.data.organisation}</strong> invited <strong>{preview.data.email}</strong>.</p>
          <Field label="Your full name" name="name" autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required autoFocus />
          {native && <>
            <PasswordField label="Choose a password" name="new-password" autoComplete="new-password" required minLength={10} maxLength={128}
              value={password} onChange={(e) => setPassword(e.target.value)} describedBy="accept-hint" />
            <PasswordField label="Confirm password" name="confirm-password" autoComplete="new-password" required minLength={10} maxLength={128}
              value={confirm} onChange={(e) => setConfirm(e.target.value)} describedBy="accept-hint" />
            <p id="accept-hint" className="auth-hint">{POLICY_HINT}</p>
          </>}
          {mismatch && <p role="alert" className="auth-error">The two passwords are not the same.</p>}
          {accept.error && <p role="alert" className="auth-error">{accept.error.message}</p>}
          <button type="submit" className="btn" disabled={accept.isPending} aria-busy={accept.isPending}>Create my account</button>
        </form>
      )}
      {accept.data && (
        <div className="auth-card" style={{ padding: 0, border: 0, background: 'none' }}>
          {accept.data.temporary_password
            ? <>
                <p>Your account <strong>{accept.data.email}</strong> is ready. Sign in with this temporary password; you choose your own at first sign-in. It is shown once.</p>
                <code aria-label="Temporary password" style={{ display: 'block', padding: '8px 12px', border: '1px solid var(--lp-color-rule-2)', borderRadius: 6, userSelect: 'all', overflowWrap: 'anywhere' }}>{accept.data.temporary_password}</code>
              </>
            : <p role="status" className="auth-ok">Your account <strong>{accept.data.email}</strong> is ready. Sign in with the password you chose.</p>}
          <Link className="btn" to="/sign-in">Go to sign in</Link>
        </div>
      )}
    </AuthShell>
  )
}
