import { toast } from 'sonner'
import { signOut } from '@/auth-client'
import { HELP_TOPICS } from '@/help'
import { setTheme } from '@/lib/theme'
import { MODULES } from '@/modules'
import type { SettingEntry } from '@/modules/types'
import { NAV } from '@/shell/nav'
import { QUICK_ACTIONS } from '@/lib/quick-actions'

/**
 * The client-side search index behind the command palette: pages, settings and help topics, built from the module manifests
 * (nav items and `settings`), the help topics and the few shell-level entries below. Nothing here is a second list of pages:
 * add a nav item or a manifest setting and search finds it. Records come from the server (`/search`), never from here.
 */
export type SearchGroup = 'Actions' | 'Pages' | 'Settings' | 'Help'
export type SearchEntry = {
  id: string
  group: SearchGroup
  label: string
  /** Extra words that find the entry but are not shown. */
  keywords: string
  permission?: string
  /** Path, with `#anchor` when opening it should scroll to and highlight one setting. */
  to?: string
  /** Done instead of navigating (theme, sign out). */
  run?: () => void
  hint?: string
}

const DENSITY_KEY = 'atlas-density' // the same key the data grid reads
const setDensity = (v: 'compact' | 'comfortable') => {
  try { localStorage.setItem(DENSITY_KEY, v) } catch { /* private mode: the choice is not kept */ }
  toast.success(`Row density: ${v}. Lists you open next use it.`)
}

/** Pages and settings that belong to the shell, not to a module. */
const SHELL_ENTRIES: Omit<SearchEntry, 'id'>[] = [
  { group: 'Pages', label: 'Your profile', to: '/account', keywords: 'account name language me user settings' },
  { group: 'Pages', label: 'Password and sessions', to: '/account/security', keywords: 'security sign in devices' },
  { group: 'Pages', label: 'Notifications', to: '/notifications', keywords: 'inbox alerts bell unread' },
  { group: 'Pages', label: 'Help', to: '/help', keywords: 'guide how to documentation support getting started' },
  { group: 'Settings', label: 'Display name', to: '/account', keywords: 'profile your name', hint: 'Your profile' },
  { group: 'Settings', label: 'Language', to: '/account', keywords: 'profile locale english', hint: 'Your profile' },
  { group: 'Settings', label: 'Your signature', to: '/account', keywords: 'sign documents pad draw upload', hint: 'Your profile' },
  { group: 'Settings', label: 'Change password', to: '/account', keywords: 'security credential reset', hint: 'Your profile' },
  { group: 'Settings', label: 'Where you are signed in', to: '/account', keywords: 'sessions devices sign out everywhere', hint: 'Your profile' },
  { group: 'Settings', label: 'Dark mode', run: () => setTheme('dark'), keywords: 'theme appearance night colour scheme', hint: 'Appearance' },
  { group: 'Settings', label: 'Light mode', run: () => setTheme('light'), keywords: 'theme appearance day colour scheme', hint: 'Appearance' },
  { group: 'Settings', label: 'Theme follows my device', run: () => setTheme('system'), keywords: 'system automatic appearance dark light', hint: 'Appearance' },
  { group: 'Settings', label: 'Compact rows in lists', run: () => setDensity('compact'), keywords: 'row density table dense spacing', hint: 'Appearance' },
  { group: 'Settings', label: 'Comfortable rows in lists', run: () => setDensity('comfortable'), keywords: 'row density table spacious spacing', hint: 'Appearance' },
  { group: 'Settings', label: 'Sign out', run: () => void signOut(), keywords: 'log out logout exit leave', hint: 'This device' },
]
// The shell entries that open a part of Your profile: the ids are on the Account page.
const ANCHORS: Record<string, string> = { 'Display name': 'prof-name', Language: 'prof-h', 'Your signature': 'sig-h', 'Change password': 'pw-h', 'Where you are signed in': 'ses-h' }

const page = (i: { to: string; label: string; keywords?: string; permission?: string }): Omit<SearchEntry, 'id'> => ({ group: 'Pages', label: i.label, to: i.to, keywords: i.keywords ?? '', permission: i.permission })
const setting = (s: SettingEntry): Omit<SearchEntry, 'id'> => ({ group: 'Settings', label: s.label, to: s.anchor ? `${s.to}#${s.anchor}` : s.to, keywords: s.keywords ?? '', permission: s.permission, hint: NAV.flatMap((g) => g.items).find((i) => i.to === s.to)?.label })

export const SEARCH_INDEX: SearchEntry[] = [
  ...QUICK_ACTIONS.map<Omit<SearchEntry, 'id'>>((a) => ({ group: 'Actions', label: a.label, to: a.to, keywords: a.keywords, permission: a.permission })),
  ...NAV.flatMap((g) => g.items).map(page),
  ...SHELL_ENTRIES.map((e) => (ANCHORS[e.label] && e.to ? { ...e, to: `${e.to}#${ANCHORS[e.label]}` } : e)),
  ...MODULES.flatMap((m) => m.settings ?? []).map(setting),
  // A guide is offered only to people who may open the page it explains.
  ...HELP_TOPICS.map<Omit<SearchEntry, 'id'>>((t) => ({ group: 'Help', label: t.title, to: `/help#help-${t.id}`, keywords: `${t.keywords ?? ''} ${t.purpose}`, hint: 'Guide', permission: NAV.flatMap((g) => g.items).find((i) => i.to === t.path)?.permission })),
].map((e, i) => ({ ...e, id: `${e.group}-${i}` }))

// Case, hyphens and a trailing plural s do not matter: "e-mail", "email" and "Emails" meet.
const norm = (s: string) => s.toLowerCase().replace(/[-_]/g, '')
const stem = (w: string) => (w.length > 3 && w.endsWith('s') ? w.slice(0, -1) : w)
const wordsOf = (s: string) => norm(s).split(/[^a-z0-9.&]+/).filter(Boolean)

/** How well one query word fits an entry: label prefix > word in label > word in keywords > substring. 0 is no match. */
function wordScore(w: string, label: string, labelWords: string[], keywordWords: string[], keywords: string): number {
  if (label.startsWith(w)) return 50
  if (labelWords.some((x) => x.startsWith(w))) return 40
  if (keywordWords.some((x) => x.startsWith(w))) return 30
  if (label.includes(w)) return 20
  if (keywords.includes(w)) return 10
  return 0
}

/** 0 when `query` does not fit the entry (every word must), else a rank: exact label > label prefix > word match > substring. */
export function scoreEntry(e: Pick<SearchEntry, 'label' | 'keywords'>, query: string): number {
  const q = norm(query).trim()
  const words = q.split(/\s+/).filter(Boolean).map(stem)
  if (words.length === 0) return 0
  const label = norm(e.label)
  const keywords = norm(e.keywords)
  const lw = wordsOf(e.label)
  const kw = wordsOf(e.keywords)
  let total = 0
  for (const w of words) {
    const s = wordScore(w, label, lw, kw, keywords)
    if (s === 0) return 0
    total += s
  }
  if (label === q) total += 1000
  else if (label.startsWith(q)) total += 500
  return total
}

const LIMIT: Record<SearchGroup, number> = { Actions: 5, Pages: 8, Settings: 6, Help: 5 }

/** The entries a user may open that fit `query`, best first, at most a few per group. `can` is the same check the sidebar uses. */
export function searchIndex(query: string, can: (p: string) => boolean): Record<SearchGroup, SearchEntry[]> {
  const out: Record<SearchGroup, SearchEntry[]> = { Actions: [], Pages: [], Settings: [], Help: [] }
  const ranked = SEARCH_INDEX.filter((e) => !e.permission || can(e.permission))
    .map((e) => ({ e, s: scoreEntry(e, query) }))
    .filter((x) => x.s > 0)
    .sort((a, b) => b.s - a.s)
  for (const { e } of ranked) if (out[e.group].length < LIMIT[e.group]) out[e.group].push(e)
  return out
}
