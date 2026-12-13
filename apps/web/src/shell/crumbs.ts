import { APPS } from './spaces'

// Pure and React-free on purpose: e2e/breadcrumbs.spec.ts checks it directly.

/** Pages that are not menu items (so not in a module manifest), by their first address segment. */
const EXTRA: Record<string, string> = {
  account: 'Profile', help: 'Help', notifications: 'Notifications', design: 'Design system', approvals: 'My inbox', 'audit-chain': 'Ledger integrity',
  new: 'New', edit: 'Edit', security: 'Security', accept: 'Accept',
}
/** Labels of the menu items, from the module manifests: the address /stock-ledger is "Movement ledger", never "stock-ledger". */
const FROM_MANIFESTS = new Map(APPS.map((a) => [a.item.to.replace(/^\//, ''), a.item.label]))

export const isId = (s: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-/.test(s)

/** "stock-ledger" becomes "Stock ledger": the fallback for an address nobody has named yet. Never shown raw. */
export const titleCase = (slug: string) => {
  const words = decodeURIComponent(slug).replace(/[-_]+/g, ' ').trim()
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : slug
}

/** The label of one address segment. `first` is whether it is the top-level segment (a menu item) or a sub-page (New, Edit, a record). */
export function crumbLabel(segment: string, first: boolean, recordName?: string): string {
  if (isId(segment)) return recordName ?? 'Record'
  if (first) return FROM_MANIFESTS.get(segment) ?? EXTRA[segment] ?? titleCase(segment)
  return EXTRA[segment] ?? titleCase(segment)
}

/** Where you are, from the address: one crumb per segment, each linking to its own path. */
export function crumbsFor(pathname: string, recordName?: string): { to: string; label: string }[] {
  const parts = pathname.split('/').filter(Boolean)
  return parts.map((p, i) => ({ to: '/' + parts.slice(0, i + 1).join('/'), label: crumbLabel(p, i === 0, recordName) }))
}
