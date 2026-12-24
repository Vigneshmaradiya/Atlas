import { useState, type FormEvent } from 'react'
import { Link, Navigate, useNavigate } from 'react-router'
import { AuthFailure, signIn, tryDemo } from '@/auth-client'
import { useAuth } from '@/auth-context'
import { useDemoDays } from '@/lib/demo'
import { logoUrl, useHostOrg } from '@/lib/host-org'
import { afterSignIn } from '@/lib/partner-token'
import { Splash } from '@/shell/Gate'
import { AuthShell, Field, PasswordField, POLICY_HINT } from './parts'

/** What to tell the person. The server answers the same for every sign-in failure, and so does this. */
function words(e: unknown): string {
  if (e instanceof AuthFailure) {
    if (e.code === 'invalid_credentials') return 'The email or password is not right. Check them and try again.'
    if (e.code === 'rate_limited') return 'Too many attempts. Wait a few minutes, then try again.'
    return e.message
  }
  return 'Atlas could not reach the server. Check your connection and try again.'
}

/** Atlas's own sign-in page (ADR 0021): email and password, with "keep me signed in", and a first-sign-in step for people who
 * were given a temporary password. */
export default function SignInPage() {
  const { user, loading, error: startup, ended } = useAuth()
  const navigate = useNavigate()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [remember, setRemember] = useState(true) // on by default: without it the 12 hour session cookie ends with the browser and people are asked again
  const [next, setNext] = useState('')
  const [confirm, setConfirm] = useState('')
  const [step, setStep] = useState<'sign-in' | 'choose'>('sign-in')
  const [error, setError] = useState<string>()
  const [pending, setPending] = useState(false)
  const demoDays = useDemoDays() // non-null on a demo server (ADR 0042): offers the shared demo organisation
  const { org, loading: orgLoading } = useHostOrg() // on acme.example.com: the organisation's name and logo; the lookup is narrowed to it

  if (loading || orgLoading) return <Splash />
  if (user) return <Navigate to={afterSignIn()} replace />

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending) return
    if (step === 'choose' && next !== confirm) { setError('The two new passwords are not the same.'); return }
    setPending(true)
    setError(undefined)
    try {
      await signIn(email, password, remember, step === 'choose' ? next : undefined, org?.slug)
      navigate(afterSignIn(), { replace: true })
    } catch (err) {
      if (err instanceof AuthFailure && err.code === 'password_change_required') { setStep('choose'); setError(undefined) } else setError(words(err))
    } finally {
      setPending(false)
    }
  }

  async function demo() {
    if (pending) return
    setPending(true)
    setError(undefined)
    try {
      await tryDemo()
      navigate(afterSignIn(), { replace: true })
    } catch (err) {
      setError(words(err))
    } finally {
      setPending(false)
    }
  }

  const choosing = step === 'choose'
  return (
    <AuthShell title={choosing ? 'Choose your password' : org ? `Sign in to ${org.name}` : 'Sign in'}>
      {org?.has_logo && <img src={logoUrl(org.slug)} alt={`${org.name} logo`} style={{ maxHeight: 56, maxWidth: '100%', objectFit: 'contain', justifySelf: 'start' }} />}
      {startup && <p role="alert" className="auth-error">{startup}</p>}
      {ended && !user && <p role="status" className="auth-hint">Your session has ended. Sign in again to carry on where you were.</p>}
      <form method="post" action="/sign-in" onSubmit={submit} aria-describedby={error ? 'signin-error' : undefined}>
        {choosing
          ? <p>You signed in with a temporary password. Choose your own to continue.</p>
          : <>
              <Field label="Email" type="email" name="username" autoComplete="username" inputMode="email" autoFocus required
                value={email} onChange={(e) => setEmail(e.target.value)} invalid={!!error} describedBy={error ? 'signin-error' : undefined} />
              <PasswordField label="Password" name="password" autoComplete="current-password" required
                value={password} onChange={(e) => setPassword(e.target.value)} invalid={!!error} describedBy={error ? 'signin-error' : undefined} />
            </>}
        {choosing && <>
          <PasswordField label="New password" name="new-password" autoComplete="new-password" required autoFocus minLength={10} maxLength={128}
            value={next} onChange={(e) => setNext(e.target.value)} describedBy="signin-hint" />
          <PasswordField label="Confirm new password" name="confirm-password" autoComplete="new-password" required minLength={10} maxLength={128}
            value={confirm} onChange={(e) => setConfirm(e.target.value)} describedBy="signin-hint" />
          <p id="signin-hint" className="auth-hint">{POLICY_HINT}</p>
        </>}
        {error && <p id="signin-error" role="alert" className="auth-error">{error}</p>}
        {!choosing && (
          <div className="auth-row">
            <label className="auth-check"><input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />Keep me signed in</label>
            <Link to="/forgot-password" className="auth-foot">Forgot your password?</Link>
          </div>
        )}
        <button type="submit" className="btn" disabled={pending} aria-busy={pending}>{pending ? 'Signing in…' : choosing ? 'Set password and sign in' : 'Sign in'}</button>
      </form>
      {!choosing && !org && demoDays !== null && (
        <>
          <button type="button" className="btn" onClick={() => void demo()} disabled={pending}>Try with demo data</button>
          <p className="auth-hint">No sign-up. You get a visitor account in a shared demo organisation that is reset every night, and that account lasts {demoDays} {demoDays === 1 ? 'day' : 'days'}. Do not enter real data.</p>
        </>
      )}
      {!choosing && (org
        ? <Link to="/join" className="auth-foot">Ask to join {org.name}</Link>
        : <Link to="/signup" className="auth-foot">New here? Create your organisation</Link>)}
    </AuthShell>
  )
}
