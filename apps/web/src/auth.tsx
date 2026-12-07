import type { User } from 'oidc-client-ts'
import { useEffect, useState, type ReactNode } from 'react'
import { userManager } from '@/auth-client'
import { Ctx, type AuthState } from '@/auth-context'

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
