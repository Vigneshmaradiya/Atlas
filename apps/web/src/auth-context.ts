import type { User } from 'oidc-client-ts'
import { createContext, useContext } from 'react'

export type AuthState = { user: User | null; loading: boolean }
export const Ctx = createContext<AuthState>({ user: null, loading: true })
export const useAuth = () => useContext(Ctx)
