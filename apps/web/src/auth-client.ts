import { UserManager } from 'oidc-client-ts'

// Who is signed in, and the access token for API calls. Two modes, chosen by the API (GET /api/auth/config, ADR 0046):
//  - native: Atlas's own sign-in page. The access token lives only in this module's memory; the refresh token is an
//    HttpOnly cookie the page never sees, used to renew the access token silently.
//  - keycloak: the redirect flow (authorization code with PKCE) as before.

export type Mode = 'native' | 'keycloak'
export type Profile = { sub: string; email?: string; name?: string; given_name?: string; preferred_username?: string }
export type AuthUser = { profile: Profile }
export type AuthState = { user: AuthUser | null; loading: boolean; mode?: Mode; error?: string }

/** A failed sign-in call. `code` is the API's machine code (invalid_credentials, rate_limited, password_change_required, ...). */
export class AuthFailure extends Error {
  constructor(readonly status: number, readonly code: string, message: string) { super(message) }
}

let state: AuthState = { user: null, loading: true }
const listeners = new Set<() => void>()
function set(next: Partial<AuthState>) {
  state = { ...state, ...next }
  listeners.forEach((l) => l())
}
export const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l) } }
export const getState = () => state
export const getMode = () => state.mode

// ---- keycloak (redirect flow) ----
let kc: UserManager | undefined
const manager = () => (kc ??= new UserManager({
  authority: process.env.NEXT_PUBLIC_OIDC_AUTHORITY ?? 'http://localhost:8080/realms/atlas',
  client_id: process.env.NEXT_PUBLIC_OIDC_CLIENT_ID ?? 'atlas-web',
  redirect_uri: `${window.location.origin}/callback`,
  post_logout_redirect_uri: window.location.origin,
  scope: 'openid profile email',
}))

/** Finishes the redirect flow on /callback. */
export const completeRedirectSignIn = () => manager().signinRedirectCallback()

// ---- native ----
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
  set({ user: { profile: { sub: s.user.subject, email: s.user.email ?? undefined, name, given_name: name?.split(' ')[0], preferred_username: s.user.email ?? undefined } }, error: undefined })
}

/** Renews the access token from the refresh cookie. One call at a time here, and one at a time across tabs (Web Locks),
 * because every renewal replaces the cookie and presenting an old one looks like theft. True when signed in afterwards. */
export function refreshNative(): Promise<boolean> {
  inflight ??= (async () => {
    try {
      const run = () => fetch('/api/auth/refresh', { method: 'POST', headers: XHR, credentials: 'same-origin' })
      const res = await (navigator.locks ? navigator.locks.request('atlas-refresh', run) : run())
      if (res.ok) { apply(await res.json() as Issued); return true }
      if (res.status === 401) clearLocal() // no session, or it ended
      return false
    } catch {
      return false // offline or the server is restarting: keep what we have, try again later
    }
  })().finally(() => { inflight = undefined })
  return inflight
}

async function failure(res: Response): Promise<AuthFailure> {
  const body = await res.json().catch(() => undefined) as { error?: { code?: string; message?: string } } | undefined
  return new AuthFailure(res.status, body?.error?.code ?? 'error', body?.error?.message ?? 'Something went wrong. Try again.')
}

/** Native sign-in. Throws AuthFailure. `newPassword` completes a first sign-in with a temporary password. */
export async function signIn(email: string, password: string, remember: boolean, newPassword?: string, organisation?: string) {
  const res = await fetch('/api/auth/login', {
    method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ email, password, remember, new_password: newPassword, organisation }),
  })
  if (!res.ok) throw await failure(res)
  apply(await res.json() as Issued)
}

export type SignUpInput = { organisation: string; slug: string; admin_name: string; email: string; password: string; invite_code?: string; website?: string }
/** Creates an organisation and signs its first administrator in (ADR 0047). Throws AuthFailure. */
export async function signUp(input: SignUpInput) {
  const res = await fetch('/api/signup', {
    method: 'POST', credentials: 'same-origin',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(input),
  })
  if (!res.ok) throw await failure(res)
  apply(await res.json() as Issued)
}

// ---- both modes ----
let started: Promise<void> | undefined
/** Works out the mode and restores a session if there is one. Safe to call from anywhere, any number of times. */
export function init(): Promise<void> {
  started ??= (async () => {
    let mode: Mode
    try {
      const res = await fetch('/api/auth/config')
      mode = res.ok ? (await res.json() as { mode: Mode }).mode : 'keycloak' // an API from before native sign-in
    } catch {
      started = undefined
      set({ loading: false, error: 'Atlas could not reach the server. Check your connection and try again.' })
      return
    }
    set({ mode, error: undefined })
    if (mode === 'native') {
      await refreshNative()
    } else {
      const m = manager()
      const toUser = (u: Awaited<ReturnType<typeof m.getUser>>) => (u && !u.expired ? { profile: u.profile as Profile } : null)
      set({ user: toUser(await m.getUser()) })
      m.events.addUserLoaded((u) => set({ user: toUser(u) }))
      m.events.addUserUnloaded(() => set({ user: null }))
      m.events.addAccessTokenExpired(() => set({ user: null }))
    }
    set({ loading: false })
  })()
  return started
}

/** The bearer token for an API call, renewed first when it is about to expire. Null when signed out. */
export async function getAccessToken(): Promise<string | null> {
  if (state.mode === 'keycloak') {
    const u = await manager().getUser()
    return u && !u.expired ? u.access_token : null
  }
  if (!state.user) return null
  if (!token || token.expiresAt - Date.now() < 30_000) await refreshNative()
  return token?.value ?? null
}

/** From the front page: the redirect flow, or Atlas's own sign-in page. */
export function beginSignIn(navigate: (to: string) => void) {
  if (state.mode === 'keycloak') void manager().signinRedirect()
  else navigate('/sign-in')
}

/** Ends the session here and on the server, then returns to the front page. */
export async function signOut() {
  if (state.mode === 'keycloak') return manager().signoutRedirect()
  await fetch('/api/auth/logout', { method: 'POST', headers: XHR, credentials: 'same-origin' }).catch(() => undefined)
  clearLocal()
  window.location.assign('/')
}

/** After "sign out everywhere" or a password change the cookie is already gone server-side; forget the token too. */
export function forgetSession() {
  if (state.mode === 'keycloak') void manager().removeUser()
  clearLocal()
}

/** The API refused a token it should have accepted (and a renewal did not help): forget the session and start over. */
export async function sessionRejected() {
  if (state.mode === 'keycloak') {
    await manager().removeUser()
    window.location.assign('/')
  } else {
    await signOut() // also ends the server session, so the next page load does not silently sign in again
  }
}

export const authHeaders = XHR
