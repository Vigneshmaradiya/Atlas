import type { LucideIcon } from 'lucide-react'
import type { ComponentType, LazyExoticComponent } from 'react'

/** A named work area (ADR 0049). Each nav item says which space(s) it belongs to; the user's permissions decide which spaces appear. */
export type SpaceId = 'buying' | 'selling' | 'warehouse' | 'accounting' | 'production' | 'controlling' | 'administration' | 'reports'

export type NavItem = { to: string; label: string; icon: LucideIcon; permission?: string; keywords?: string; /** Overrides the group's space for this item. */ space?: SpaceId | SpaceId[] }
export type NavGroup = { label: string; /** The space this group's items belong to unless an item says otherwise. Home has none. */ space?: SpaceId; items: NavItem[] }

/**
 * What a business module tells the shell about itself (ADR 0016). The sidebar, command palette and routes are all
 * built from manifests, so adding a module never edits the shell. Pages load on demand, one chunk per module.
 */
export type ModuleManifest = {
  /** Stable id, also the key of the per-tenant enablement switch. */
  id: string
  /** The navigation group this module contributes. */
  nav: NavGroup & { space: SpaceId }
  /** Routes relative to the app root. */
  routes: { path: string; page: LazyExoticComponent<ComponentType> }[]
}
