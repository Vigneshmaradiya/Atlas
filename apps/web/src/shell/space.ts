import { createContext, useContext } from 'react'
import type { SpaceId } from '@/modules/types'
import type { Access } from '@/shell/spaces'

/** 'all' is the Overview: Home with every app the person may use. Anything else is one space. */
export type Active = SpaceId | 'all'
export type SpaceState = { access: Access; active: Active; setActive: (a: Active) => void }

export const SpaceContext = createContext<SpaceState>({ access: { spaces: [], apps: [], hidden: [] }, active: 'all', setActive: () => {} })

/** The space the person works in now, and the apps they may open. Chosen in the shell bar, remembered per user. */
export const useSpace = () => useContext(SpaceContext)
