import type { LucideIcon } from 'lucide-react'
import type { ComponentType, LazyExoticComponent } from 'react'

export type NavItem = { to: string; label: string; icon: LucideIcon; permission?: string; keywords?: string }
export type NavGroup = { label: string; items: NavItem[] }

/**
 * What a business module tells the shell about itself (ADR 0016). The sidebar, command palette and routes are all
 * built from manifests, so adding a module never edits the shell. Pages load on demand, one chunk per module.
 */
export type ModuleManifest = {
  /** Stable id, also the key of the per-tenant enablement switch. */
  id: string
  /** The navigation group this module contributes. */
  nav: NavGroup
  /** Routes relative to the app root. */
  routes: { path: string; page: LazyExoticComponent<ComponentType> }[]
}
