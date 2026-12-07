import { UserManager, type User } from 'oidc-client-ts'
import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'

// Authorization-code flow with PKCE against the identity provider (Keycloak in dev).
export const userManager = new UserManager({
  authority: process.env.NEXT_PUBLIC_OIDC_AUTHORITY ?? 'http://localhost:8080/realms/atlas',
  client_id: process.env.NEXT_PUBLIC_OIDC_CLIENT_ID ?? 'atlas-web',
  redirect_uri: `${window.location.origin}/callback`,
  post_logout_redirect_uri: window.location.origin,
  scope: 'openid profile email',
})

type AuthState = { user: User | null; loading: boolean }
const Ctx = createContext<AuthState>({ user: null, loading: true })
export const useAuth = () => useContext(Ctx)

export function AuthProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<AuthState>({ user: null, loading: true })
  useEffect(() => {
    const set = (user: User | null) => setState({ user: user && !user.expired ? user : null, loading: false })
    userManager.getUser().then(set)
    userManager.events.addUserLoaded(set)
    userManager.events.addUserUnloaded(() => set(null))
    userManager.events.addAccessTokenExpired(() => set(null))
  }, [])
  return <Ctx.Provider value={state}>{children}</Ctx.Provider>
}
