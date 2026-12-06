import { cn } from '@/lib/utils'

/** The Atlas mark: a brass tile with a serif A, and the wordmark. */
export function Brand({ collapsed, tenant }: { collapsed?: boolean; tenant?: string }) {
  return (
    <div className="flex items-center gap-3">
      <div className="grid size-9 shrink-0 place-items-center rounded-lg bg-brass font-display text-2xl leading-none text-brass-foreground" aria-hidden>A</div>
      <div className={cn('min-w-0', collapsed && 'sr-only')}>
        <div className="font-display text-xl leading-none tracking-tight">Atlas</div>
        {tenant && <div className="mt-1 truncate text-xs text-sidebar-foreground/75">{tenant}</div>}
      </div>
    </div>
  )
}
