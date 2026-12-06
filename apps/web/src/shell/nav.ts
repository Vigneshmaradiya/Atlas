import { LayoutGrid } from 'lucide-react'
import { MODULES } from '@/modules'
import type { NavGroup } from '@/modules/types'

export type { NavGroup, NavItem } from '@/modules/types'

/** The application's map, built from module manifests. An item shows only to users holding its permission (the API still enforces access). */
export const NAV: NavGroup[] = [
  { label: 'Overview', items: [{ to: '/', label: 'Home', icon: LayoutGrid, keywords: 'launchpad dashboard' }] },
  ...MODULES.map((m) => m.nav),
]

export const visibleNav = (can: (p: string) => boolean) =>
  NAV.map((g) => ({ ...g, items: g.items.filter((i) => !i.permission || can(i.permission)) })).filter((g) => g.items.length > 0)
