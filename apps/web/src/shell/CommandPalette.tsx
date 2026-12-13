import { useQuery } from '@tanstack/react-query'
import { CornerDownLeft, Search } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { QUICK_ACTIONS } from '@/lib/quick-actions'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'
import { visibleNav } from '@/shell/nav'

type Item = { id: string; label: string; hint?: ReactNode; icon?: ReactNode; to: string }

/** Jump anywhere or find an order: Ctrl/Cmd+K from any screen. Only offers what the user may open. */
export function CommandPalette({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const { can } = useMe()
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

  const items = useMemo<{ heading: string; items: Item[] }[]>(() => {
    const q = text.trim().toLowerCase()
    const match = (s: string) => !q || s.toLowerCase().includes(q)
    const pages = visibleNav(can).flatMap((g) => g.items).filter((i) => match(`${i.label} ${i.keywords ?? ''}`))
      .map<Item>((i) => ({ id: i.to, label: i.label, to: i.to, icon: <i.icon className="size-4" aria-hidden /> }))
    const actions = QUICK_ACTIONS.filter((a) => can(a.permission) && match(`${a.label} ${a.keywords}`))
      .map<Item>((a) => ({ id: `action-${a.to}`, label: a.label, to: a.to, icon: <a.icon className="size-4" aria-hidden /> }))
    const docs = (found.data?.groups ?? []).map((g) => ({
      heading: g.heading,
      items: g.hits.map<Item>((h) => ({ id: `${g.kind}-${h.id}`, label: h.label, to: h.link, hint: h.hint ? <span className="truncate text-muted-foreground">{h.hint}</span> : undefined })),
    }))
    return [{ heading: 'Actions', items: actions }, ...docs, { heading: 'Go to', items: pages }].filter((g) => g.items.length > 0)
  }, [text, can, found.data])

  const flat = items.flatMap((g) => g.items)
  // A new search or a different number of results puts the highlight back on the first row.
  const resetKey = `${text}|${flat.length}`
  const [seenKey, setSeenKey] = useState(resetKey)
  if (resetKey !== seenKey) { setSeenKey(resetKey); setActive(0) }
  const go = (i?: Item) => { if (i) { onOpenChange(false); navigate(i.to) } }

  let n = -1
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false} className="top-[18%] translate-y-0 gap-0 overflow-hidden p-0 sm:max-w-xl sm:p-0">
        <DialogTitle className="sr-only">Search and navigate</DialogTitle>
        <DialogDescription className="sr-only">Type to find a page, a document, a supplier or a product. Use the arrow keys and Enter.</DialogDescription>
        <div className="flex items-center gap-3 border-b px-6">
          <Search className="size-4 text-muted-foreground" aria-hidden />
          <input
            autoFocus
            role="combobox"
            aria-expanded
            aria-controls="palette-list"
            aria-activedescendant={flat[active] ? `palette-${flat[active].id}` : undefined}
            aria-label="Search pages and documents"
            placeholder="Search documents, people and pages…"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => Math.min(a + 1, flat.length - 1)) }
              if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => Math.max(a - 1, 0)) }
              if (e.key === 'Enter') { e.preventDefault(); go(flat[active]) }
            }}
            className="h-14 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
        </div>
        <div id="palette-list" role="listbox" className="max-h-80 overflow-y-auto p-3">
          {items.map((g) => (
            <div key={g.heading} role="group" aria-label={g.heading} className="pb-1">
              <div className="px-2 py-1.5 text-xs font-medium text-muted-foreground">{g.heading}</div>
              {g.items.map((i) => {
                n += 1
                const idx = n
                return (
                  <div key={i.id} id={`palette-${i.id}`} role="option" aria-selected={idx === active} onMouseMove={() => setActive(idx)} onClick={() => go(i)}
                    className={cn('flex min-h-10 cursor-pointer items-center gap-3 rounded-pill px-4 py-2 text-sm', idx === active && 'bg-accent')}>
                    <span className="text-muted-foreground">{i.icon}</span>
                    <span className="flex-1 truncate">{i.label}</span>
                    {i.hint}
                    {idx === active && <CornerDownLeft className="size-3.5 text-muted-foreground" aria-hidden />}
                  </div>
                )
              })}
            </div>
          ))}
          {flat.length === 0 && <p className="px-3 py-8 text-center text-sm text-muted-foreground">{found.isFetching ? 'Searching…' : 'Nothing found.'}</p>}
        </div>
      </DialogContent>
    </Dialog>
  )
}
