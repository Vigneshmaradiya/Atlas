import { useState, type FormEvent } from 'react'
import { Link, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { AuthShell, PasswordField, POLICY_HINT } from './parts'

/** Where a reset link lands: choose a new password. The link works once, within 30 minutes. */
export default function ResetPage() {
  const token = useSearchParams()[0].get('token') ?? ''
  const [password, setPassword] = useState('')
  const [confirm, setConfirm] = useState('')
  const [pending, setPending] = useState(false)
  const [done, setDone] = useState(false)
  const [error, setError] = useState<string>()

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending) return
    if (password !== confirm) { setError('The two passwords are not the same.'); return }
    setPending(true)
    setError(undefined)
    const res = await api.POST('/auth/reset-password', { body: { token, password } }).catch(() => undefined)
    setPending(false)
    if (res?.response.ok) setDone(true)
    else if (!res) setError('Atlas could not reach the server. Check your connection and try again.')
    else setError((res.error as { error?: { message?: string } } | undefined)?.error?.message ?? 'The password could not be set. Try again.')
  }

  if (!token) {
    return (
      <AuthShell title="This link is not valid">
        <p role="alert" className="auth-error">The reset link is incomplete. Open the whole link, or ask for a new one.</p>
        <Link className="auth-foot" to="/forgot-password">Ask for a new link</Link>
      </AuthShell>
    )
  }
  if (done) {
    return (
      <AuthShell title="Password set">
        <p role="status" className="auth-ok">Your new password is ready. Every device has been signed out.</p>
        <Link className="btn" to="/sign-in">Sign in</Link>
      </AuthShell>
    )
  }
  return (
    <AuthShell title="Choose a new password">
      <form onSubmit={submit}>
        <PasswordField label="New password" name="new-password" autoComplete="new-password" autoFocus required minLength={10} maxLength={128}
          value={password} onChange={(e) => setPassword(e.target.value)} describedBy="reset-hint" />
        <PasswordField label="Confirm new password" name="confirm-password" autoComplete="new-password" required minLength={10} maxLength={128}
          value={confirm} onChange={(e) => setConfirm(e.target.value)} describedBy="reset-hint" />
        <p id="reset-hint" className="auth-hint">{POLICY_HINT}</p>
        {error && <p role="alert" className="auth-error">{error}</p>}
        <button type="submit" className="btn" disabled={pending} aria-busy={pending}>{pending ? 'Saving…' : 'Set password'}</button>
      </form>
    </AuthShell>
  )
}
