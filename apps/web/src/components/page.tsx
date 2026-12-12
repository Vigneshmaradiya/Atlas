import { AlertTriangle, CheckCircle2, Inbox, Info, XCircle } from 'lucide-react'
import { useEffect, type ReactNode } from 'react'
import { Link, useLocation } from 'react-router'
import { ApiFailure } from '@/api/call'
import { useAuth } from '@/auth-context'
import { dropRecent } from '@/lib/recent'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'

/** The top of every page: the title with the page's primary actions on one line, the description below on one measure. */
export function PageHeader({ title, description, actions }: {
  title: ReactNode
  description?: ReactNode
  actions?: ReactNode
}) {
  return (
    <header className="space-y-1.5 pb-1">
      <div className="flex min-h-9 flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <h1 className="min-w-0 text-2xl leading-tight font-semibold tracking-tight text-balance">{title}</h1>
        {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
      </div>
      {description && <p className="max-w-3xl text-sm text-muted-foreground">{description}</p>}
    </header>
  )
}

const STRIPS = {
  info: { box: 'border-info/30 bg-info-soft', icon: Info, tone: 'text-info', role: 'status' },
  success: { box: 'border-success/30 bg-success-soft', icon: CheckCircle2, tone: 'text-success', role: 'status' },
  warning: { box: 'border-warning/30 bg-warning-soft', icon: AlertTriangle, tone: 'text-warning', role: 'status' },
  error: { box: 'border-destructive/30 bg-destructive-soft', icon: XCircle, tone: 'text-destructive', role: 'alert' },
} as const

/** A short message above the content it concerns: information, success, a warning or an error. Never a toast for what should stay visible. */
export function MessageStrip({ tone = 'info', title, children, className }: { tone?: keyof typeof STRIPS; title?: ReactNode; children: ReactNode; className?: string }) {
  const t = STRIPS[tone]
  const Icon = t.icon
  return (
    <div role={t.role} className={cn('flex items-start gap-3 rounded-lg border px-4 py-2.5 text-sm', t.box, className)}>
      <Icon className={cn('mt-0.5 size-4 shrink-0', t.tone)} aria-hidden />
      <div className="min-w-0 flex-1">{title && <p className="font-medium">{title}</p>}<div className={title ? 'text-foreground/80' : undefined}>{children}</div></div>
    </div>
  )
}

/** A titled block of a page. */
export function Section({ title, description, actions, children, className }: {
  title?: ReactNode
  description?: ReactNode
  actions?: ReactNode
  children: ReactNode
  className?: string
}) {
  return (
    <section className={cn('space-y-3', className)}>
      {(title || actions) && (
        <div className="flex flex-wrap items-end justify-between gap-2">
          <div>
            {title && <h2 className="text-base font-semibold tracking-tight">{title}</h2>}
            {description && <p className="text-sm text-muted-foreground">{description}</p>}
          </div>
          {actions}
        </div>
      )}
      {children}
    </section>
  )
}

export function EmptyState({ title, hint, action, icon, className }: { title: string; hint?: ReactNode; action?: ReactNode; icon?: ReactNode; className?: string }) {
  return (
    <div className={cn('flex flex-col items-center gap-2 rounded-xl border border-dashed px-6 py-12 text-center', className)}>
      <div className="text-muted-foreground" aria-hidden>{icon ?? <Inbox className="size-8" strokeWidth={1.25} />}</div>
      <p className="font-medium">{title}</p>
      {hint && <p className="max-w-sm text-sm text-muted-foreground">{hint}</p>}
      {action && <div className="pt-2">{action}</div>}
    </div>
  )
}

/** A failed load, announced to screen readers, with a way to try again. */
export function ErrorState({ error, onRetry, className }: { error: Error; onRetry?: () => void; className?: string }) {
  if (error instanceof ApiFailure && error.status === 404) return <NotFound className={className} />
  return (
    <div role="alert" className={cn('flex items-start gap-3 rounded-xl border border-destructive/30 bg-destructive-soft px-4 py-3 text-sm', className)}>
      <AlertTriangle className="mt-0.5 size-4 shrink-0 text-destructive" aria-hidden />
      <div className="flex-1">
        <p className="font-medium text-destructive">Something went wrong</p>
        <p className="text-foreground/80">{error.message}</p>
      </div>
      {onRetry && <Button variant="outline" size="sm" onClick={onRetry}>Try again</Button>}
    </div>
  )
}

/** A record that does not exist (deleted, mistyped, or from before a data reset): trying again cannot help, so it links back to the list. */
function NotFound({ className }: { className?: string }) {
  const { pathname } = useLocation()
  const sub = useAuth().user?.profile.sub
  useEffect(() => { if (sub) dropRecent(sub, pathname) }, [sub, pathname])
  const list = pathname.split('/').slice(0, 2).join('/') || '/'
  return (
    <div role="alert" className={cn('flex items-start gap-3 rounded-xl border bg-muted/40 px-4 py-3 text-sm', className)}>
      <Info className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />
      <div className="flex-1">
        <p className="font-medium">This record does not exist</p>
        <p className="text-muted-foreground">It may have been removed, or the link is out of date.</p>
      </div>
      <Button variant="outline" size="sm" render={<Link to={list} />}>Back to the list</Button>
    </div>
  )
}

/** Placeholder rows while a table loads (keeps the layout from jumping). */
export function TableSkeleton({ rows = 5, cols = 4 }: { rows?: number; cols?: number }) {
  return (
    <div className="space-y-2" role="status" aria-label="Loading">
      {Array.from({ length: rows }, (_, r) => (
        <div key={r} className="flex gap-4">
          {Array.from({ length: cols }, (_, c) => <Skeleton key={c} className="h-9 flex-1" />)}
        </div>
      ))}
    </div>
  )
}

const STATUS = {
  draft: { label: 'Draft', variant: 'neutral' },
  approved: { label: 'Approved', variant: 'info' },
  partially_received: { label: 'Partially received', variant: 'warning' },
  received: { label: 'Received', variant: 'success' },
  cancelled: { label: 'Cancelled', variant: 'destructive' },
  submitted: { label: 'Submitted', variant: 'warning' },
  rejected: { label: 'Rejected', variant: 'destructive' },
  converted: { label: 'Converted', variant: 'success' },
  open: { label: 'Open', variant: 'warning' },
  closed: { label: 'Closed', variant: 'neutral' },
  posted: { label: 'Posted', variant: 'success' },
  active: { label: 'Active', variant: 'info' },
  fulfilled: { label: 'Fulfilled', variant: 'success' },
  released: { label: 'Released', variant: 'neutral' },
  sent: { label: 'Sent', variant: 'info' },
  accepted: { label: 'Accepted', variant: 'success' },
  expired: { label: 'Expired', variant: 'neutral' },
  confirmed: { label: 'Confirmed', variant: 'info' },
  partially_delivered: { label: 'Partially delivered', variant: 'warning' },
  delivered: { label: 'Delivered', variant: 'success' },
  void: { label: 'Void', variant: 'destructive' },
  unpaid: { label: 'Unpaid', variant: 'warning' },
  partially_paid: { label: 'Partially paid', variant: 'warning' },
  paid: { label: 'Paid', variant: 'success' },
  not_invoiced: { label: 'Not invoiced', variant: 'neutral' },
  partly_invoiced: { label: 'Partly invoiced', variant: 'warning' },
  invoiced: { label: 'Invoiced', variant: 'success' },
  nothing_delivered: { label: 'Nothing delivered', variant: 'neutral' },
  needs_answer: { label: 'Needs your answer', variant: 'warning' },
} as const

/** Purchase order status as a labelled pill. Colour is never the only signal: the label always shows. */
/** Fiori's object status: the state is coloured text, not a pill (a pill competes with the data). */
const TONE: Record<string, string> = { success: 'text-success', warning: 'text-warning', info: 'text-info', destructive: 'text-destructive', neutral: 'text-muted-foreground' }
export function StatusBadge({ status }: { status: string }) {
  const s = STATUS[status as keyof typeof STATUS] ?? { label: status.replace('_', ' '), variant: 'neutral' as const }
  return <span className={cn('whitespace-nowrap font-semibold', TONE[s.variant] ?? 'text-muted-foreground')}>{s.label}</span>
}

/** Active or inactive master data, as a labelled pill. */
export function ActiveBadge({ active }: { active: boolean }) {
  return <span className={cn('font-semibold', active ? 'text-success' : 'text-muted-foreground')}>{active ? 'Active' : 'Inactive'}</span>
}
