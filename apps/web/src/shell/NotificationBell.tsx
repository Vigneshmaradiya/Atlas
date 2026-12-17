import { useQuery } from '@tanstack/react-query'
import { Bell } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { dedupeNotifications, useMarkRead } from '@/lib/notifications'
import { NotificationRow } from '@/screens/Notifications'

/** The bell: how many things are new for you, and the latest few without leaving the page. */
export function NotificationBell() {
  const [open, setOpen] = useState(false)
  const { one, all } = useMarkRead()
  const count = useQuery({ queryKey: ['notifications', 'count'], refetchInterval: 60_000, staleTime: 30_000,
    queryFn: async () => (await ok(api.GET('/notifications/unread-count'))).unread })
  const latest = useQuery({ queryKey: ['notifications', 'latest'], enabled: open, staleTime: 10_000,
    queryFn: () => ok(api.GET('/notifications', { params: { query: { limit: 8 } } })) })
  const n = count.data ?? 0
  return (
    <DropdownMenu open={open} onOpenChange={setOpen}>
      <DropdownMenuTrigger render={<Button variant="secondary" size="icon" className="relative" aria-label={n > 0 ? `Notifications, ${n} unread` : 'Notifications'} />}>
        <Bell className="size-[1.125rem]" aria-hidden />
        {n > 0 && <span aria-hidden className="absolute -top-1 -right-1 grid min-w-5 place-items-center rounded-full bg-destructive px-1 text-[0.65rem] leading-5 font-semibold text-background tabular-nums ring-2 ring-background">{n > 99 ? '99+' : n}</span>}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-96 max-w-[calc(100vw-1rem)] p-0">
        <div className="flex items-center justify-between border-b px-5 py-3">
          <h2 className="text-sm font-semibold">Notifications</h2>
          <Button variant="secondary" size="sm" disabled={n === 0 || all.isPending} onClick={() => all.mutate()}>Mark all as read</Button>
        </div>
        <div className="max-h-96 overflow-y-auto">
          {latest.isPending ? <p className="px-4 py-6 text-center text-sm text-muted-foreground">Loading…</p> :
            latest.error ? <p className="px-4 py-6 text-center text-sm text-destructive">Could not load notifications.</p> :
            latest.data.items.length === 0 ? <p className="px-4 py-6 text-center text-sm text-muted-foreground">You are all caught up.</p> : (
              <ul className="divide-y">
                {dedupeNotifications(latest.data.items).map((x) => <li key={x.id}><NotificationRow n={x} onOpen={() => { setOpen(false); if (!x.read_at) one.mutate(x.id) }} /></li>)}
              </ul>
            )}
        </div>
        <div className="border-t px-4 py-2 text-center"><Link to="/notifications" onClick={() => setOpen(false)} className="text-sm text-primary hover:underline">See all notifications</Link></div>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
