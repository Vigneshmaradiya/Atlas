import type { LucideIcon } from 'lucide-react'
import type { ComponentType, LazyExoticComponent } from 'react'

/** A named work area. Each nav item says which space(s) it belongs to; the user's permissions decide which spaces appear. */
export type SpaceId = 'buying' | 'selling' | 'warehouse' | 'accounting' | 'production' | 'controlling' | 'administration' | 'reports'

export type NavItem = { to: string; label: string; icon: LucideIcon; permission?: string; keywords?: string; /** Overrides the group's space for this item. */ space?: SpaceId | SpaceId[] }
export type NavGroup = { label: string; /** The space this group's items belong to unless an item says otherwise. Home has none. */ space?: SpaceId; items: NavItem[] }

/**
 * A setting that lives inside a page rather than being a page of its own, so the command palette can find it.
 * `anchor` is the id of the element on the page that opening the result scrolls to and highlights. Never list a secret's value here.
 */
export type SettingEntry = { label: string; to: string; anchor?: string; keywords?: string; permission?: string }

/**
 * What a business module tells the shell about itself. The sidebar, command palette and routes are all
 * built from manifests, so adding a module never edits the shell. Pages load on demand, one chunk per module.
 */
export type ModuleManifest = {
  /** Stable id, also the key of the per-tenant enablement switch. */
  id: string
  /** The navigation group this module contributes. */
  nav: NavGroup & { space: SpaceId }
  /** Settings inside this module's pages that search should find (the pages themselves come from `nav`). */
  settings?: SettingEntry[]
  /** Routes relative to the app root. */
  routes: { path: string; page: LazyExoticComponent<ComponentType> }[]
}
