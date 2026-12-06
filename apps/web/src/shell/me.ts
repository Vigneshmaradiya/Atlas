import { createContext, useContext } from 'react'
import type { components } from '@/api/schema'

export type Me = components['schemas']['Me']
export type MeState = { me?: Me; loading: boolean; error?: Error; can: (permission: string) => boolean; hasModule: (id: string) => boolean }

export const MeContext = createContext<MeState>({ loading: true, can: () => false, hasModule: () => false })

/** The signed-in user's tenant and permissions. `can` only decides what to SHOW; the API enforces every action. */
export const useMe = () => useContext(MeContext)
