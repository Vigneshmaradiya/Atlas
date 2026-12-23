import { useQuery } from '@tanstack/react-query'
import { Clock, CornerDownLeft, FileText, LifeBuoy, Search, Settings2 } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useAuth } from '@/auth-context'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { readRecent } from '@/lib/recent'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'
import { NAV } from '@/shell/nav'
import { scoreEntry, searchIndex, type SearchEntry } from '@/shell/search-index'
import { QUICK_ACTIONS } from '@/lib/quick-actions'

type Item = { id: string; label: string; hint?: string; icon?: ReactNode; to?: string; run?: () => void }
type Group = { heading: string; items: Item[] }

const SUGGESTIONS = ['purchase order', 'smtp', 'dark mode', 'api key', 'password', 'new quotation']
const icon = (g: SearchEntry['group']) => g === 'Settings' ? <Settings2 className="size-4" aria-hidden /> : g === 'Help' ? <LifeBuoy className="size-4" aria-hidden /> : undefined

/**
 * Jump anywhere or find anything: Ctrl/Cmd+K from any screen. Records come from the server (it decides what this user may read);
 * pages, settings and help come from the local search index. Only what the user may open is offered.
 */
export function CommandPalette({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const { can } = useMe()
  const { user } = useAuth()
  const navigate = useNavigate()
  const [text, setText] = useState('')
  const [term, setTerm] = useState('')
  const [active, setActive] = useState(0)

  useEffect(() => {
    const t = setTimeout(() => setTerm(text.trim()), 200)
    return () => clearTimeout(t)
  }, [text])
  // Closing clears the search. Done while rendering (React's way to reset state when an input changes), not in an effect.
  const [wasOpen, setWasOpen] = useState(open)
  if (open !== wasOpen) { setWasOpen(open); if (!open) { setText(''); setTerm('') } }

  // The server decides what this user may find; it answers per kind of record, at most five each.
  const found = useQuery({
    queryKey: ['search', term],
    enabled: open && term.length >= 2,
    staleTime: 30_000,
    queryFn: () => ok(api.GET('/search', { params: { query: { q: term } } })),
  })
  // Saved reports and dashboards: the lists the Reports pages already load (they hold only what this person may see).
  const reports = useQuery({ queryKey: ['saved-reports'], enabled: open && can('report.read'), staleTime: 30_000, queryFn: () => ok(api.GET('/saved-reports')) })
  const dashboards = useQuery({ queryKey: ['dashboards'], enabled: open && can('report.read'), staleTime: 30_000, queryFn: () => ok(api.GET('/dashboards')) })

  const q = text.trim()
  const groups = useMemo<Group[]>(() => {
    const local = searchIndex(q, can)
    const fromEntry = (e: SearchEntry): Item => ({ id: e.id, label: e.label, hint: e.hint, to: e.to, run: e.run, icon: icon(e.group) })
    const nav = (to: string) => NAV.flatMap((g) => g.items).find((i) => i.to === to)
    if (!q) {
      const actions = QUICK_ACTIONS.filter((a) => can(a.permission)).slice(0, 6).map<Item>((a) => ({ id: `action-${a.to}`, label: a.label, to: a.to, icon: <a.icon className="size-4" aria-hidden /> }))
      const recent = readRecent(user?.profile.sub ?? '').map<Item>((r) => ({ id: `recent-${r.to}`, label: r.label, hint: r.kind, to: r.to, icon: <Clock className="size-4" aria-hidden /> }))
      const pages = NAV.flatMap((g) => g.items).filter((i) => !i.permission || can(i.permission))
        .map<Item>((i) => ({ id: `page-${i.to}`, label: i.label, to: i.to, icon: <i.icon className="size-4" aria-hidden /> }))
      return [{ heading: 'Actions', items: actions }, { heading: 'Recent', items: recent }, { heading: 'Pages', items: pages }].filter((g) => g.items.length > 0)
    }
    const records = (found.data?.groups ?? []).map<Group>((g) => ({
      heading: g.heading,
      items: g.hits.map<Item>((h) => ({ id: `${g.kind}-${h.id}`, label: h.label, hint: h.hint ?? undefined, to: h.link, icon: <FileText className="size-4" aria-hidden /> })),
    }))
    const mine = (name: string) => scoreEntry({ label: name, keywords: '' }, q) > 0
    const saved: Item[] = [
      ...(dashboards.data ?? []).filter((d) => mine(d.name)).slice(0, 3).map<Item>((d) => ({ id: `dashboard-${d.id}`, label: d.name, hint: 'Dashboard', to: `/dashboards?d=${d.id}`, icon: <FileText className="size-4" aria-hidden /> })),
      ...(reports.data ?? []).filter((r) => mine(r.name)).slice(0, 3).map<Item>((r) => ({ id: `report-${r.id}`, label: r.name, hint: 'Saved report', to: '/reports', icon: <FileText className="size-4" aria-hidden /> })),
    ]
    // Pages the user opens by name come first (a page is what a short word usually means), then records and the rest.
    const pageItems = local.Pages.map((e) => ({ ...fromEntry(e), icon: (() => { const n = nav(e.to ?? ''); return n ? <n.icon className="size-4" aria-hidden /> : undefined })() }))
    const actionItems = local.Actions.map((e) => { const a = QUICK_ACTIONS.find((x) => x.to === e.to); return { ...fromEntry(e), icon: a && <a.icon className="size-4" aria-hidden /> } })
    return [
      { heading: 'Actions', items: actionItems },
      ...records,
      { heading: 'Reports and dashboards', items: saved },
      { heading: 'Pages', items: pageItems },
      { heading: 'Settings', items: local.Settings.map(fromEntry) },
      { heading: 'Help', items: local.Help.map(fromEntry) },
    ].filter((g) => g.items.length > 0)
  }, [q, can, found.data, reports.data, dashboards.data, user])

  const flat = groups.flatMap((g) => g.items)
  // A new search or a different number of results puts the highlight back on the first row.
  const resetKey = `${text}|${flat.length}`
  const [seenKey, setSeenKey] = useState(resetKey)
  if (resetKey !== seenKey) { setSeenKey(resetKey); setActive(0) }
  useEffect(() => { document.getElementById(`palette-opt-${active}`)?.scrollIntoView({ block: 'nearest' }) }, [active])
  const go = (i?: Item) => {
    if (!i) return
    onOpenChange(false)
    if (i.run) i.run()
    else if (i.to) navigate(i.to)
  }

  const searching = q.length >= 2 && found.isFetching
  const status = flat.length === 0 ? (searching ? 'Searching' : 'No results') : `${flat.length} ${flat.length === 1 ? 'result' : 'results'}${searching ? ', still searching' : ''}`
  let n = -1
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false} className="top-[12%] translate-y-0 gap-0 overflow-hidden p-0 sm:top-[18%] sm:max-w-xl sm:p-0">
        <DialogTitle className="sr-only">Search and navigate</DialogTitle>
        <DialogDescription className="sr-only">Type to find a page, a setting, a help topic, a document, a supplier or a person. Use the arrow keys and Enter.</DialogDescription>
        <div className="flex items-center gap-3 border-b px-4 sm:px-6">
          <Search className="size-4 shrink-0 text-muted-foreground" aria-hidden />
          <input
            autoFocus
            role="combobox"
            aria-expanded
            aria-controls="palette-list"
            aria-activedescendant={flat[active] ? `palette-opt-${active}` : undefined}
            aria-label="Search pages and documents"
            placeholder="Search anything…"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => Math.min(a + 1, flat.length - 1)) }
              if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => Math.max(a - 1, 0)) }
              if (e.key === 'Enter') { e.preventDefault(); go(flat[active]) }
            }}
            className="h-14 min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
        </div>
        <p role="status" className="sr-only">{status}</p>
        <div id="palette-list" role="listbox" aria-label="Results" className="max-h-[min(24rem,60dvh)] overflow-y-auto p-2 sm:p-3">
          {groups.map((g) => (
            <div key={g.heading} role="group" aria-label={`${g.heading}, ${g.items.length}`} className="pb-1">
              <div className="flex items-center justify-between px-2 py-1.5 text-xs font-medium text-muted-foreground">
                <span>{g.heading}</span><span className="tabular-nums">{g.items.length}</span>
              </div>
              {g.items.map((i) => {
                n += 1
                const idx = n
                return (
                  <div key={i.id} id={`palette-opt-${idx}`} role="option" aria-selected={idx === active} onMouseMove={() => setActive(idx)} onClick={() => go(i)}
                    className={cn('flex min-h-10 cursor-pointer items-center gap-3 rounded-pill px-3 py-2 text-sm sm:px-4', idx === active && 'bg-accent')}>
                    <span className="shrink-0 text-muted-foreground">{i.icon}</span>
                    <span className="min-w-0 flex-1 truncate">{i.label}</span>
                    {i.hint && <span className="max-w-[40%] shrink-0 truncate text-muted-foreground">{i.hint}</span>}
                    {idx === active && <CornerDownLeft className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />}
                  </div>
                )
              })}
            </div>
          ))}
          {flat.length === 0 && (
            <div className="px-3 py-6 text-center text-sm text-muted-foreground">
              <p>{searching ? 'Searching…' : `Nothing found for “${q}”.`}</p>
              {!searching && (
                <>
                  <p className="mt-3">Try a document number, a name, or a word like:</p>
                  <div className="mt-2 flex flex-wrap justify-center gap-2">
                    {SUGGESTIONS.map((s) => <button key={s} type="button" onClick={() => setText(s)} className="rounded-pill bg-muted px-3 py-1.5 text-xs text-foreground hover:bg-accent">{s}</button>)}
                  </div>
                </>
              )}
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}
