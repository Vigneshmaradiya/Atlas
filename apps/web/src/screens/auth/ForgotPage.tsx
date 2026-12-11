import { useState, type FormEvent } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { authHeaders } from '@/auth-client'
import { AuthShell, Field } from './parts'

/** Asks for a password reset link. The answer is the same for every address, so nothing is revealed. */
export default function ForgotPage() {
  const [email, setEmail] = useState('')
  const [pending, setPending] = useState(false)
  const [sent, setSent] = useState(false)
  const [error, setError] = useState<string>()

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending) return
    setPending(true)
    setError(undefined)
    const { response } = await api.POST('/auth/forgot-password', { body: { email }, headers: authHeaders }).catch(() => ({ response: undefined }))
    setPending(false)
    if (response?.ok) setSent(true)
    else if (response?.status === 429) setError('Too many requests. Wait a few minutes, then try again.')
    else setError('Atlas could not send the request. Check your connection and try again.')
  }

  if (sent) {
    return (
      <AuthShell title="Check with your administrator">
        <p role="status" className="auth-ok">If that address has an account, a reset link is ready.</p>
        <p>This installation does not send email yet, so ask your administrator to copy the link for you from Users in Atlas. It works once, for 30 minutes.</p>
        <Link className="auth-foot" to="/sign-in">Back to sign in</Link>
      </AuthShell>
    )
  }
  return (
    <AuthShell title="Reset your password">
      <form onSubmit={submit}>
        <p>Enter the email address of your account.</p>
        <Field label="Email" type="email" name="username" autoComplete="username" inputMode="email" autoFocus required
          value={email} onChange={(e) => setEmail(e.target.value)} invalid={!!error} describedBy={error ? 'forgot-error' : undefined} />
        {error && <p id="forgot-error" role="alert" className="auth-error">{error}</p>}
        <button type="submit" className="btn" disabled={pending} aria-busy={pending}>{pending ? 'Sending…' : 'Get a reset link'}</button>
      </form>
      <Link className="auth-foot" to="/sign-in">Back to sign in</Link>
    </AuthShell>
  )
}
