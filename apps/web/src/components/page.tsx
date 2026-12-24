import { AlertTriangle, CheckCircle2, Inbox, Info, XCircle } from 'lucide-react'
import { useEffect, type ReactNode } from 'react'
import { Link, useLocation } from 'react-router'
import { ApiFailure, plainMessage, referenceOf } from '@/api/call'
import { ErrorReference } from '@/components/error-reference'
import { useAuth } from '@/auth-context'
import { dropRecent } from '@/lib/recent'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { StatusPill, type Tone } from '@/components/pills'
import { cn } from '@/lib/utils'

/**
 * The top of every page: the title (32px) with its description under it on one measure, and the page's actions aligned to the right on the
 * same line. Put secondary actions first and the ONE primary action last. The breadcrumb above it is drawn by the shell from the module manifests.
 */
export function PageHeader({ title, description, actions }: {
  title: ReactNode
  description?: ReactNode
  actions?: ReactNode
}) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-3 pb-1">
      <div className="min-w-0 flex-1 basis-80 space-y-1.5">
        <h1 className="font-display text-[1.75rem] leading-tight font-normal tracking-[-0.02em] text-balance sm:text-4xl">{title}</h1>
        {description && <p className="max-w-3xl text-sm text-muted-foreground">{description}</p>}
      </div>
      {actions && <div className="flex flex-wrap items-center justify-end gap-2">{actions}</div>}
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
    <div role={t.role} className={cn('flex items-start gap-3 rounded-card border px-5 py-3 text-sm', t.box, className)}>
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
    <section className={cn('space-y-4', className)}>
      {(title || actions) && (
        <div className="flex flex-wrap items-end justify-between gap-2">
          <div>
            {title && <h2 className="text-lg font-medium tracking-[-0.01em]">{title}</h2>}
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
    <div className={cn('flex flex-col items-center gap-2 rounded-card border border-dashed border-input/60 bg-card/60 px-6 py-14 text-center', className)}>
      <div className="grid size-16 place-items-center rounded-full bg-muted text-muted-foreground shadow-field" aria-hidden>{icon ?? <Inbox className="size-7" strokeWidth={1.5} />}</div>
      <p className="font-medium">{title}</p>
      {hint && <p className="max-w-sm text-sm text-muted-foreground">{hint}</p>}
      {action && <div className="pt-2">{action}</div>}
    </div>
  )
}

/** A failed load, announced to screen readers, with a way to try again. */
export function ErrorState({ error, onRetry, className }: { error: Error; onRetry?: () => void; className?: string }) {
  if (error instanceof ApiFailure && error.status === 404) return <NotFound className={className} reference={error.requestId} />
  return (
    <div role="alert" className={cn('flex items-start gap-3 rounded-card border border-destructive/30 bg-destructive-soft px-5 py-4 text-sm', className)}>
      <AlertTriangle className="mt-0.5 size-4 shrink-0 text-destructive" aria-hidden />
      <div className="flex-1">
        <p className="font-medium text-destructive">Something went wrong</p>
        <p className="text-foreground/80">{plainMessage(error)}</p>
        <ErrorReference id={referenceOf(error)} />
      </div>
      {onRetry && <Button variant="outline" size="sm" onClick={onRetry}>Try again</Button>}
    </div>
  )
}

/** A record that does not exist (deleted, mistyped, or from before a data reset): trying again cannot help, so it links back to the list. */
function NotFound({ className, reference }: { className?: string; reference?: string }) {
  const { pathname } = useLocation()
  const sub = useAuth().user?.profile.sub
  useEffect(() => { if (sub) dropRecent(sub, pathname) }, [sub, pathname])
  const list = pathname.split('/').slice(0, 2).join('/') || '/'
  return (
    <div role="alert" className={cn('flex items-start gap-3 rounded-card border bg-muted/40 px-5 py-4 text-sm', className)}>
      <Info className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden />
      <div className="flex-1">
        <p className="font-medium">This record does not exist</p>
        <p className="text-muted-foreground">It may have been removed, or the link is out of date.</p>
        <ErrorReference id={reference} />
      </div>
      <Button variant="outline" size="sm" render={<Link to={list} />}>Back to the list</Button>
    </div>
  )
}

/** Placeholder rows while a table loads (keeps the layout from jumping). */
/** Same template as a DataGrid: a header pill, then rows of the same height with cells padded like real cells, so nothing jumps when data arrives. */
export function TableSkeleton({ rows = 5, cols = 4, dense = false }: { rows?: number; cols?: number; dense?: boolean }) {
  return (
    <div role="status" aria-label="Loading">
      <div className="flex h-(--control-sm) items-center gap-4 rounded-pill bg-grid-head px-4">
        {Array.from({ length: cols }, (_, c) => <Skeleton key={c} className="h-3 flex-1 bg-muted-foreground/15" />)}
      </div>
      {Array.from({ length: rows }, (_, r) => (
        <div key={r} className={cn('flex items-center gap-4 border-b border-border/60 px-4', dense ? 'h-9' : 'h-14')}>
          {Array.from({ length: cols }, (_, c) => <Skeleton key={c} className="h-4 flex-1" />)}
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

/** A document status as a labelled pill. Colour is never the only signal: the label always shows. */
export function StatusBadge({ status }: { status: string }) {
  const s = STATUS[status as keyof typeof STATUS] ?? { label: status.replaceAll('_', ' '), variant: 'neutral' as const }
  return <StatusPill tone={s.variant as Tone}>{s.label}</StatusPill>
}

/** Active or inactive master data, as a labelled pill. */
export function ActiveBadge({ active }: { active: boolean }) {
  return <StatusPill tone={active ? 'success' : 'neutral'}>{active ? 'Active' : 'Inactive'}</StatusPill>
}
