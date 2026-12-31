import { netFetch } from '@/api/net'

// Who is signed in, and the access token for API calls (ADR 0021, 0051). Atlas's own sign-in page is the only way in. The
// access token lives only in this module's memory; the refresh token is an HttpOnly cookie the page never sees, used to
// renew the access token silently.

export type Profile = { sub: string; email?: string; name?: string; given_name?: string; preferred_username?: string }
export type AuthUser = { profile: Profile }
/** `ended`: a signed-in session was ended by the server (expired or revoked), as opposed to never having been signed in. */
export type AuthState = { user: AuthUser | null; loading: boolean; error?: string; ended?: boolean }

/** A failed sign-in call. `code` is the API's machine code (invalid_credentials, rate_limited, password_change_required, ...). */
export class AuthFailure extends Error {
  constructor(readonly status: number, readonly code: string, message: string, readonly field?: string, readonly requestId?: string) { super(message) }
}

let state: AuthState = { user: null, loading: true }
const listeners = new Set<() => void>()
function set(next: Partial<AuthState>) {
  state = { ...state, ...next }
  listeners.forEach((l) => l())
}
export const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l) } }
export const getState = () => state

const XHR = { 'X-Requested-With': 'atlas' } // cookie-authenticated POSTs carry it: a cross-site page cannot add it
type Issued = { access_token: string; expires_in: number; user: { subject: string; email?: string | null; display_name?: string | null } }
let token: { value: string; expiresAt: number } | null = null
let timer: ReturnType<typeof setTimeout> | undefined
let inflight: Promise<boolean> | undefined

function clearLocal() {
  token = null
  clearTimeout(timer)
  set({ user: null })
}

function apply(s: Issued) {
  token = { value: s.access_token, expiresAt: Date.now() + s.expires_in * 1000 }
  clearTimeout(timer)
  // Renew a minute before expiry, so a person working in the page never meets an expired token.
  timer = setTimeout(() => void refreshNative(), Math.max(5_000, s.expires_in * 1000 - 60_000))
  const name = s.user.display_name ?? undefined
  set({ user: { profile: { sub: s.user.subject, email: s.user.email ?? undefined, name, given_name: name?.split(' ')[0], preferred_username: s.user.email ?? undefined } }, error: undefined, ended: undefined })
}

/** Renews the access token from the refresh cookie. One call at a time here, and one at a time across tabs (Web Locks),
 * because every renewal replaces the cookie and presenting an old one looks like theft. True when signed in afterwards. */
export function refreshNative(): Promise<boolean> {
  inflight ??= (async () => {
    try {
      const run = () => netFetch('/api/auth/refresh', { method: 'POST', headers: XHR, credentials: 'same-origin' })
      const res = await (navigator.locks ? navigator.locks.request('atlas-refresh', run) : run())
      if (res.ok) { apply(await res.json() as Issued); return true }
      if (res.status === 401) { const was = !!state.user; clearLocal(); if (was) set({ ended: true }) } // no session, or it ended
      return false
    } catch {
      if (!state.user) set({ loading: false, error: 'Atlas could not reach the server. Check your connection and try again.' })
      return false // offline or the server is restarting: keep what we have, try again later
    }
  })().finally(() => { inflight = undefined })
  return inflight
}

async function failure(res: Response): Promise<AuthFailure> {
  const body = await res.json().catch(() => undefined) as { error?: { code?: string; message?: string; field?: string; request_id?: string } } | undefined
  return new AuthFailure(res.status, body?.error?.code ?? 'error', body?.error?.message ?? 'Something went wrong. Try again.', body?.error?.field, body?.error?.request_id)
}

/** Signs in. Throws AuthFailure. `newPassword` completes a first sign-in with a temporary password; `code` is the two-step code (the API answers `mfa_required` without it). */
export async function signIn(email: string, password: string, remember: boolean, newPassword?: string, organisation?: string, code?: string) {
  const res = await netFetch('/api/auth/login', {
    method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email, password, remember, new_password: newPassword, organisation, code }),
  })
  if (!res.ok) throw await failure(res)
  apply(await res.json() as Issued)
}

export type SignUpInput = { organisation: string; slug: string; admin_name: string; email: string; password: string; invite_code?: string; website?: string }
/** Creates an organisation and signs its first administrator in (ADR 0022). Throws AuthFailure. */
export async function signUp(input: SignUpInput) {
  const res = await netFetch('/api/signup', {
    method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!res.ok) throw await failure(res)
  apply(await res.json() as Issued)
}

/** "Try with demo data" (ADR 0042): a throw-away user in the shared demo organisation, signed in at once. Throws AuthFailure. */
export async function tryDemo() {
  const res = await netFetch('/api/demo/try', {
    method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({}),
  })
  if (!res.ok) throw await failure(res)
  apply(await res.json() as Issued)
}

let started: Promise<void> | undefined
/** Restores a session if there is one. Safe to call from anywhere, any number of times. */
export function init(): Promise<void> {
  started ??= refreshNative().then(() => {
    if (state.error) started = undefined // the server was unreachable: a later call tries again
    set({ loading: false })
  })
  return started
}

/** The bearer token for an API call, renewed first when it is about to expire. Null when signed out. */
export async function getAccessToken(): Promise<string | null> {
  if (!state.user) return null
  if (!token || token.expiresAt - Date.now() < 30_000) await refreshNative()
  return token?.value ?? null
}

/** From the front page: Atlas's own sign-in page. */
export function beginSignIn(navigate: (to: string) => void) {
  navigate('/sign-in')
}

/** Ends the session here and on the server, then returns to the front page. */
export async function signOut() {
  await fetch('/api/auth/logout', { method: 'POST', headers: XHR, credentials: 'same-origin' }).catch(() => undefined)
  clearLocal()
  window.location.assign('/')
}

/** After "sign out everywhere" or a password change the cookie is already gone server-side; forget the token too. */
export function forgetSession() {
  clearLocal()
}

// Browsers slow timers in background tabs and a laptop may sleep through the renewal: renew on return and on reconnect.
function wake() {
  if (state.user && (!token || token.expiresAt - Date.now() < 120_000)) void refreshNative()
}
if (typeof window !== 'undefined') {
  document.addEventListener('visibilitychange', () => { if (document.visibilityState === 'visible') wake() })
  window.addEventListener('online', wake)
}

export const authHeaders = XHR
