import { useQuery } from '@tanstack/react-query'
import { CornerDownLeft, FilePlus2, Search } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { useNavigate } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { StatusBadge } from '@/components/page'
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

  const orders = useQuery({
    queryKey: ['palette-orders', term],
    enabled: open && term.length >= 2 && can('purchase_order.read'),
    queryFn: () => ok(api.GET('/purchase-orders', { params: { query: { q: term, limit: 5 } } })),
  })

  const items = useMemo<{ heading: string; items: Item[] }[]>(() => {
    const q = text.trim().toLowerCase()
    const match = (s: string) => !q || s.toLowerCase().includes(q)
    const pages = visibleNav(can).flatMap((g) => g.items).filter((i) => match(`${i.label} ${i.keywords ?? ''}`))
      .map<Item>((i) => ({ id: i.to, label: i.label, to: i.to, icon: <i.icon className="size-4" aria-hidden /> }))
    const actions: Item[] = can('purchase_order.write') && match('new purchase order create')
      ? [{ id: 'new-po', label: 'New purchase order', to: '/purchase-orders/new', icon: <FilePlus2 className="size-4" aria-hidden /> }] : []
    const found = (orders.data?.items ?? []).map<Item>((o) => ({ id: o.id, label: o.number, to: `/purchase-orders/${o.id}`, hint: <span className="flex items-center gap-2"><span className="text-muted-foreground">{o.supplier_name}</span><StatusBadge status={o.status} /></span> }))
    return [{ heading: 'Actions', items: actions }, { heading: 'Go to', items: pages }, { heading: 'Purchase orders', items: found }].filter((g) => g.items.length > 0)
  }, [text, can, orders.data])

  const flat = items.flatMap((g) => g.items)
  // A new search or a different number of results puts the highlight back on the first row.
  const resetKey = `${text}|${flat.length}`
  const [seenKey, setSeenKey] = useState(resetKey)
  if (resetKey !== seenKey) { setSeenKey(resetKey); setActive(0) }
  const go = (i?: Item) => { if (i) { onOpenChange(false); navigate(i.to) } }

  let n = -1
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent showCloseButton={false} className="top-[18%] translate-y-0 gap-0 overflow-hidden p-0 sm:max-w-xl">
        <DialogTitle className="sr-only">Search and navigate</DialogTitle>
        <DialogDescription className="sr-only">Type to find a page or a purchase order. Use the arrow keys and Enter.</DialogDescription>
        <div className="flex items-center gap-3 border-b px-4">
          <Search className="size-4 text-muted-foreground" aria-hidden />
          <input
            autoFocus
            role="combobox"
            aria-expanded
            aria-controls="palette-list"
            aria-activedescendant={flat[active] ? `palette-${flat[active].id}` : undefined}
            aria-label="Search pages and purchase orders"
            placeholder="Search pages, or an order number…"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => Math.min(a + 1, flat.length - 1)) }
              if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => Math.max(a - 1, 0)) }
              if (e.key === 'Enter') { e.preventDefault(); go(flat[active]) }
            }}
            className="h-12 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
        </div>
        <div id="palette-list" role="listbox" className="max-h-80 overflow-y-auto p-2">
          {items.map((g) => (
            <div key={g.heading} role="group" aria-label={g.heading} className="pb-1">
              <div className="px-2 py-1.5 text-xs font-medium text-muted-foreground">{g.heading}</div>
              {g.items.map((i) => {
                n += 1
                const idx = n
                return (
                  <div key={i.id} id={`palette-${i.id}`} role="option" aria-selected={idx === active} onMouseMove={() => setActive(idx)} onClick={() => go(i)}
                    className={cn('flex cursor-pointer items-center gap-3 rounded-lg px-2 py-2 text-sm', idx === active && 'bg-accent')}>
                    <span className="text-muted-foreground">{i.icon}</span>
                    <span className="flex-1 truncate">{i.label}</span>
                    {i.hint}
                    {idx === active && <CornerDownLeft className="size-3.5 text-muted-foreground" aria-hidden />}
                  </div>
                )
              })}
            </div>
          ))}
          {flat.length === 0 && <p className="px-3 py-8 text-center text-sm text-muted-foreground">{orders.isFetching ? 'Searching…' : 'Nothing found.'}</p>}
        </div>
      </DialogContent>
    </Dialog>
  )
}
