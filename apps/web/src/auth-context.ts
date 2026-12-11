import { useEffect, useSyncExternalStore } from 'react'
import { getState, init, subscribe } from '@/auth-client'

/** Who is signed in (and how this installation signs people in). Starts the session check on first use. */
export function useAuth() {
  useEffect(() => { void init() }, [])
  return useSyncExternalStore(subscribe, getState, getState)
}
