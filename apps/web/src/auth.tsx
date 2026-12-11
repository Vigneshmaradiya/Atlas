import { useEffect, type ReactNode } from 'react'
import { init } from '@/auth-client'

/** Starts the session check for everything below it. The state itself lives in auth-client (shared by every screen). */
export function AuthProvider({ children }: { children: ReactNode }) {
  useEffect(() => { void init() }, [])
  return children
}
