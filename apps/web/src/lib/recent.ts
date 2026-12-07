/** Records the user opened lately, kept in this browser per user so Home can offer them again. Nothing leaves the browser. */
export type RecentItem = { to: string; label: string; kind: 'Order' | 'Supplier' | 'Product' }

const MAX = 6
const key = (sub: string) => `atlas-recent:${sub}`

export function readRecent(sub: string): RecentItem[] {
  try { return JSON.parse(localStorage.getItem(key(sub)) ?? '[]') as RecentItem[] } catch { return [] }
}

/** Forgets an item, once its record turns out not to exist any more. */
export function dropRecent(sub: string, to: string) {
  const left = readRecent(sub).filter((r) => r.to !== to)
  try { localStorage.setItem(key(sub), JSON.stringify(left)) } catch { /* blocked: the stale item stays */ }
}

/** Puts the item first, drops an older copy of it, keeps the newest six. */
export function pushRecent(sub: string, item: RecentItem) {
  const next = [item, ...readRecent(sub).filter((r) => r.to !== item.to)].slice(0, MAX)
  try { localStorage.setItem(key(sub), JSON.stringify(next)) } catch { /* storage full or blocked: Home just shows fewer items */ }
}
