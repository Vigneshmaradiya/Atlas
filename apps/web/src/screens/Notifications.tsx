import { useQuery } from '@tanstack/react-query'
import { Bell, CheckCheck } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { EmptyState, ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDateTime } from '@/lib/format'
import { dedupeNotifications, KIND, useMarkRead, type Notification } from '@/lib/notifications'
import { cn } from '@/lib/utils'

const PAGE = 20

/** One row: what happened, to which document, when. Opening it marks it read and goes to the document. */
export function NotificationRow({ n, onOpen }: { n: Notification; onOpen: () => void }) {
  const k = KIND[n.kind] ?? KIND.document_approved
  const body = (
    <>
      <k.icon className={cn('mt-0.5 size-4 shrink-0', k.tone)} aria-hidden />
      <span className="min-w-0 flex-1">
        <span className={cn('block text-sm', !n.read_at && 'font-medium')}>{n.title}</span>
        {n.body && <span className="block truncate text-xs text-muted-foreground">{n.body}</span>}
        <span className="block text-xs text-muted-foreground">{k.label} · {formatDateTime(n.created_at)}</span>
      </span>
      {!n.read_at && <span className="mt-1.5 size-2 shrink-0 rounded-full bg-primary"><span className="sr-only">Unread</span></span>}
    </>
  )
  const cls = 'flex items-start gap-3 px-4 py-3 text-left hover:bg-accent/50'
  return n.link
    ? <Link to={n.link} onClick={onOpen} className={cls}>{body}</Link>
    : <button type="button" onClick={onOpen} className={cn(cls, 'w-full')}>{body}</button>
}

/** The full notifications page: everything that was sent to you, newest first. */
export default function Notifications() {
  const [unreadOnly, setUnreadOnly] = useState(false)
  const [limit, setLimit] = useState(PAGE)
  const { one, all } = useMarkRead()
  const list = useQuery({
    queryKey: ['notifications', 'list', unreadOnly, limit],
    queryFn: () => ok(api.GET('/notifications', { params: { query: { unread: unreadOnly || undefined, limit } } })),
    staleTime: 15_000,
  })
  const unread = list.data?.unread ?? 0
  return (
    <div className="space-y-4">
      <PageHeader title="Notifications" description="Approvals waiting for you, decisions on your documents, stock and production shortages, and invoices that fall due."
        actions={<Button variant="outline" disabled={unread === 0 || all.isPending} onClick={() => all.mutate()}><CheckCheck className="size-4" aria-hidden />Mark all as read</Button>} />
      <div role="group" aria-label="Filter" className="flex gap-2">
        <Button size="sm" variant={unreadOnly ? 'outline' : 'secondary'} aria-pressed={!unreadOnly} onClick={() => setUnreadOnly(false)}>All</Button>
        <Button size="sm" variant={unreadOnly ? 'secondary' : 'outline'} aria-pressed={unreadOnly} onClick={() => setUnreadOnly(true)}>Unread{unread > 0 ? ` (${unread})` : ''}</Button>
      </div>
      <section aria-label="Notifications" className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
        {list.error ? <ErrorState error={list.error} onRetry={() => void list.refetch()} className="m-3" /> :
          list.isPending ? <div className="space-y-3 p-4"><Skeleton className="h-10 w-full" /><Skeleton className="h-10 w-full" /><Skeleton className="h-10 w-full" /></div> :
          list.data.items.length === 0 ? <EmptyState icon={<Bell className="size-5" aria-hidden />} title={unreadOnly ? 'Nothing unread' : 'No notifications yet'} hint="You will be told here when something needs you." className="m-3 border-0" /> : (
            <ul className="divide-y">
              {dedupeNotifications(list.data.items).map((n) => <li key={n.id}><NotificationRow n={n} onOpen={() => { if (!n.read_at) one.mutate(n.id) }} /></li>)}
            </ul>
          )}
      </section>
      {list.data && list.data.total > list.data.items.length && (
        <div className="flex justify-center"><Button variant="outline" onClick={() => setLimit((l) => Math.min(l + PAGE, 100))} disabled={limit >= 100}>Show more</Button></div>
      )}
    </div>
  )
}
