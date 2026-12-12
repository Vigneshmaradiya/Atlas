import { useState, type FormEvent } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { useHostOrg } from '@/lib/host-org'
import { Splash } from '@/shell/Gate'
import { AuthShell, Field, PasswordField, POLICY_HINT } from './parts'

/** Asks to join the organisation whose address this is, with an email address from one of its allowed domains (ADR 0047).
 * An administrator approves the request; until then the person cannot sign in. */
export default function JoinPage() {
  const { org, loading } = useHostOrg()
  const [name, setName] = useState('')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [website, setWebsite] = useState('') // honeypot: people never see it
  const [pending, setPending] = useState(false)
  const [sent, setSent] = useState<'pending' | 'member'>()
  const [error, setError] = useState<string>()

  if (loading) return <Splash />
  if (!org) {
    return (
      <AuthShell title="Ask to join">
        <p>Open this page from your organisation&rsquo;s own address, for example acme.example.com.</p>
        <Link className="auth-foot" to="/sign-in">Back to sign in</Link>
      </AuthShell>
    )
  }

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending || !org) return
    setPending(true)
    setError(undefined)
    const { data, error: err, response } = await api.POST('/organisations/{slug}/join-requests', {
      params: { path: { slug: org.slug } }, body: { display_name: name, email, password, website },
    }).catch(() => ({ data: undefined, error: undefined, response: undefined }))
    setPending(false)
    if (data) setSent(data.status === 'member' ? 'member' : 'pending')
    else if (response?.status === 429) setError('Too many requests. Wait a while, then try again.')
    else setError((err as { error?: { message?: string } } | undefined)?.error?.message ?? 'Atlas could not send the request. Check your connection and try again.')
  }

  if (sent) {
    return (
      <AuthShell title={sent === 'member' ? 'You are in' : 'Request sent'}>
        <p role="status" className="auth-ok">{sent === 'member' ? `You can now sign in to ${org.name}.` : `An administrator of ${org.name} has to approve your request.`}</p>
        {sent === 'pending' && <p>You can sign in with the password you chose once it is approved.</p>}
        <Link className="auth-foot" to="/sign-in">Back to sign in</Link>
      </AuthShell>
    )
  }
  return (
    <AuthShell title={`Ask to join ${org.name}`}>
      <form onSubmit={submit}>
        <p>Use your work email address. An administrator approves each request.</p>
        <Field label="Your name" name="name" autoComplete="name" autoFocus required maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
        <Field label="Work email" type="email" name="username" autoComplete="username" inputMode="email" required maxLength={254} value={email} onChange={(e) => setEmail(e.target.value)} />
        <PasswordField label="Choose a password" name="new-password" autoComplete="new-password" required minLength={10} maxLength={128} value={password} onChange={(e) => setPassword(e.target.value)} describedBy="join-hint" />
        <p id="join-hint" className="auth-hint">{POLICY_HINT}</p>
        <div aria-hidden="true" style={{ position: 'absolute', left: '-9999px' }}>
          <label>Website<input name="website" tabIndex={-1} autoComplete="off" value={website} onChange={(e) => setWebsite(e.target.value)} /></label>
        </div>
        {error && <p role="alert" className="auth-error">{error}</p>}
        <button type="submit" className="btn" disabled={pending} aria-busy={pending}>{pending ? 'Sending…' : 'Send request'}</button>
      </form>
      <Link className="auth-foot" to="/sign-in">Back to sign in</Link>
    </AuthShell>
  )
}
