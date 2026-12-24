import { useQuery } from '@tanstack/react-query'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router'
import { api } from '@/api/client'
import { AuthFailure, signUp } from '@/auth-client'
import { controlFor } from '@/lib/field-errors'
import { Splash } from '@/shell/Gate'
import { INSTALL_CMD, INSTALL_DOC } from './install'
import { AuthShell, Field, PasswordField, POLICY_HINT } from './parts'

/** The same lower-case suggestion the server makes (crates/platform/identity/src/org.rs), so the field fills in as you type. */
/** The API names the request key (`admin_name`); the controls are named for the browser's autofill (`name`, `username`, `new-password`). */
const CONTROL: Record<string, string> = { admin_name: 'name', email: 'username', password: 'new-password' }

const suggest = (name: string) => name.trim().toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+/, '').slice(0, 40).replace(/-+$/, '')

type Check = { state: 'idle' | 'checking' | 'ok' | 'bad'; text?: string }

/** "Create your organisation" (ADR 0022): organisation name, its address, the first administrator. Then the setup wizard. */
export default function SignupPage() {
  const navigate = useNavigate()
  const cfg = useQuery({ queryKey: ['signup-config'], retry: false, queryFn: async () => (await api.GET('/signup/config')).data ?? null })
  // A partner invitation pre-fills the organisation name and the contact email (they can still be changed).
  const params = useSearchParams()[0]
  const [org, setOrg] = useState(params.get('org') ?? '')
  const [slug, setSlug] = useState(suggest(params.get('org') ?? ''))
  const [slugEdited, setSlugEdited] = useState(false)
  const [admin, setAdmin] = useState('')
  const [email, setEmail] = useState(params.get('email') ?? '')
  const [password, setPassword] = useState('')
  const [code, setCode] = useState('')
  const [website, setWebsite] = useState('') // honeypot: people never see it
  const [check, setCheck] = useState<Check>({ state: 'idle' })
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string>()
  const [bad, setBad] = useState<string>() // the request key the API refused, so that control is marked
  const latest = useRef(0)

  // Live availability, a short moment after the last keystroke. Only the newest answer is used.
  useEffect(() => {
    if (!slug) { setCheck({ state: 'idle' }); return }
    setCheck({ state: 'checking' })
    const id = ++latest.current
    const t = setTimeout(async () => {
      const { data } = await api.GET('/signup/slug-available', { params: { query: { slug } } }).catch(() => ({ data: undefined }))
      if (id !== latest.current) return
      setCheck(!data ? { state: 'idle' } : data.available ? { state: 'ok', text: 'This address is free.' } : { state: 'bad', text: data.reason ?? 'This address cannot be used.' })
    }, 300)
    return () => clearTimeout(t)
  }, [slug])

  if (cfg.isPending) return <Splash />
  if (cfg.isError || !cfg.data) {
    return (
      <AuthShell title="Sign-up is unavailable">
        <p role="alert" className="auth-error">Atlas could not load the sign-up settings. Check your connection and try again.</p>
        <button type="button" className="btn" onClick={() => void cfg.refetch()} disabled={cfg.isFetching}>{cfg.isFetching ? 'Trying…' : 'Try again'}</button>
        <Link className="auth-foot" to="/">Back</Link>
      </AuthShell>
    )
  }
  if (!cfg.data.open) return <Closed />
  const base = cfg.data.base_domain

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (pending) return
    setPending(true)
    setError(undefined)
    setBad(undefined)
    const form = e.currentTarget as HTMLFormElement
    try {
      await signUp({ organisation: org, slug, admin_name: admin, email, password, invite_code: code || undefined, website })
      navigate('/setup', { replace: true }) // the setup wizard creates the first company
    } catch (err) {
      if (err instanceof AuthFailure && err.field) { setBad(err.field); controlFor(form, CONTROL[err.field] ?? err.field)?.focus() }
      setError(err instanceof AuthFailure ? (err.code === 'rate_limited' ? 'Too many attempts. Wait a while, then try again.' : err.message) : 'Atlas could not reach the server. Check your connection and try again.')
    } finally {
      setPending(false)
    }
  }

  return (
    <AuthShell title="Create your organisation">
      {cfg.data.invite_code_required && <p className="auth-hint">This installation is invitation-only. Open the invitation link you were sent, or enter its invitation code below.</p>}
      <form onSubmit={submit} onInput={() => setBad(undefined)}>
        <Field label="Organisation name" name="organisation" autoComplete="organization" autoFocus required maxLength={200} value={org} invalid={bad === 'organisation'} describedBy={bad === 'organisation' ? 'signup-error' : undefined}
          onChange={(e) => { setOrg(e.target.value); if (!slugEdited) setSlug(suggest(e.target.value)) }} />
        <Field label="Address" name="slug" autoComplete="off" required minLength={3} maxLength={40} spellCheck={false} value={slug} describedBy={bad === 'slug' ? 'signup-slug signup-error' : 'signup-slug'}
          invalid={check.state === 'bad' || bad === 'slug'} onChange={(e) => { setSlugEdited(true); setSlug(e.target.value.toLowerCase()) }} />
        <p id="signup-slug" className="auth-hint" role="status">
          {base ? `${slug || 'your-address'}.${base}` : 'Lowercase letters, digits and hyphens.'}
          {check.state === 'checking' && ' Checking…'}
          {check.text && ` ${check.text}`}
        </p>
        <Field label="Your name" name="name" autoComplete="name" required maxLength={100} value={admin} invalid={bad === 'admin_name'} describedBy={bad === 'admin_name' ? 'signup-error' : undefined} onChange={(e) => setAdmin(e.target.value)} />
        <Field label="Email" type="email" name="username" autoComplete="username" inputMode="email" required maxLength={254} value={email} invalid={bad === 'email'} describedBy={bad === 'email' ? 'signup-error' : undefined} onChange={(e) => setEmail(e.target.value)} />
        <PasswordField label="Password" name="new-password" autoComplete="new-password" required minLength={10} maxLength={128} value={password} onChange={(e) => setPassword(e.target.value)} invalid={bad === 'password'} describedBy={bad === 'password' ? 'signup-hint signup-error' : 'signup-hint'} />
        <p id="signup-hint" className="auth-hint">{POLICY_HINT}</p>
        {cfg.data.invite_code_required && <Field label="Invitation code" name="invite" autoComplete="off" required value={code} onChange={(e) => setCode(e.target.value)} />}
        <div aria-hidden="true" style={{ position: 'absolute', left: '-9999px' }}>
          <label>Website<input name="website" tabIndex={-1} autoComplete="off" value={website} onChange={(e) => setWebsite(e.target.value)} /></label>
        </div>
        {error && <p id="signup-error" role="alert" className="auth-error">{error}</p>}
        <button type="submit" className="btn" disabled={pending || check.state === 'bad'} aria-busy={pending}>{pending ? 'Creating…' : 'Create organisation'}</button>
      </form>
      <Link className="auth-foot" to="/sign-in">Already have an account? Sign in</Link>
    </AuthShell>
  )
}

/** Sign-up is closed: say why, then give three ways forward. No demo accounts here. */
function Closed() {
  const [copied, setCopied] = useState<'' | 'ok' | 'manual'>('')
  return (
    <AuthShell title="Sign-up is closed">
      <p>On this installation, organisations are created by its administrator.</p>
      <ol className="auth-steps">
        <li>
          <h2>Sign in</h2>
          <p>If your organisation already uses Atlas, sign in at its own address.</p>
          <Link className="btn" to="/sign-in">Sign in</Link>
        </li>
        <li>
          <h2>Run it yourself</h2>
          <p>On your own server, one command installs Atlas and creates your organisation.</p>
          <div className="auth-cmd"><code>{INSTALL_CMD}</code>
            <button type="button" className="btn" onClick={() => { void copyCommand(setCopied) }}>{copied === 'ok' ? 'Copied' : copied === 'manual' ? 'Select and copy' : 'Copy'}<span className="sr-only"> install command</span></button>
          </div>
          <p role="status" className="sr-only">{copied === 'ok' ? 'Install command copied' : copied === 'manual' ? 'Copying is not available on this connection, select the command and copy it' : ''}</p>
        </li>
        <li>
          <h2>Read the install guide</h2>
          <p>Prerequisites, first login, backups and upgrades.</p>
          <a className="auth-foot" href={INSTALL_DOC}>Open the install guide</a>
        </li>
      </ol>
    </AuthShell>
  )
}

// The clipboard API exists only on https and localhost; on plain http say so instead of pretending.
async function copyCommand(set: (v: 'ok' | 'manual') => void) {
  try {
    if (!navigator.clipboard) throw new Error('no clipboard')
    await navigator.clipboard.writeText(INSTALL_CMD)
    set('ok')
  } catch {
    set('manual')
  }
}
