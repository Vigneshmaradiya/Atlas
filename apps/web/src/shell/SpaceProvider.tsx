import { useMemo, useState, type ReactNode } from 'react'
import { useLocation } from 'react-router'
import { useMe } from '@/shell/me'
import { SpaceContext, type Active } from '@/shell/space'
import { accessFor, appFor } from '@/shell/spaces'

const KEY = 'atlas.space'
// Plain 'all' (set by the e2e login) forces the Overview for everyone; otherwise the key holds { [userId]: space }.
const forced = () => localStorage.getItem(KEY) === 'all'
const stored = (): Record<string, Active> => { try { const v = JSON.parse(localStorage.getItem(KEY) ?? '{}'); return v && typeof v === 'object' ? v : {} } catch { return {} } }

/** Works out the person's spaces from their permissions and the modules switched on, and keeps the chosen one. */
export function SpaceProvider({ children }: { children: ReactNode }) {
  const { me, can, hasModule } = useMe()
  const { pathname } = useLocation()
  const user = me?.user_id ?? ''
  const access = useMemo(() => accessFor(can, hasModule), [can, hasModule])
  const [choice, setChoice] = useState<Active | undefined>(() => stored()[user])
  const chosen: Active = forced() ? 'all' : choice && (choice === 'all' || access.spaces.includes(choice)) ? choice : access.spaces.length === 1 ? access.spaces[0] : 'all'
  // Opening a page of another space (a link, a bookmark, search) shows that space, so the menu always matches where you are.
  const page = appFor(pathname, access.apps)
  const active: Active = page && chosen !== 'all' && !page.spaces.includes(chosen) ? (page.spaces.find((s) => access.spaces.includes(s)) ?? 'all') : chosen
  const setActive = (a: Active) => { setChoice(a); if (user && !forced()) localStorage.setItem(KEY, JSON.stringify({ ...stored(), [user]: a })) }
  return <SpaceContext.Provider value={{ access, active, setActive }}>{children}</SpaceContext.Provider>
}
