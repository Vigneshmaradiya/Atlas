import { cn } from '@/lib/utils'
import { LogoMark } from '@/shell/Logo'
import { useMe } from '@/shell/me'

/** Mark and wordmark. Collapsed, the mark alone; the name stays available to screen readers. */
export function Brand({ collapsed }: { collapsed?: boolean }) {
  return (
    <div className="flex items-center gap-2.5">
      <LogoMark className="size-7" />
      <span className={cn('font-display text-2xl leading-none font-bold tracking-tight', collapsed && 'sr-only')}>Atlas</span>
    </div>
  )
}

/** The signed-in organisation, as its own labelled block: it is the customer's name, not part of the brand. */
export function OrgBlock({ collapsed }: { collapsed?: boolean }) {
  const { me } = useMe()
  if (!me) return null
  return (
    <div className={cn('mx-3 mt-3 rounded-card border border-sidebar-border px-4 py-2.5', collapsed && 'sr-only')}>
      <div className="text-xs text-sidebar-foreground/70">Organisation</div>
      <div className="truncate text-sm font-medium">{me.tenant_name}</div>
    </div>
  )
}
