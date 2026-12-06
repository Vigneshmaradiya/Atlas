import { ChevronsLeft, ChevronsRight } from 'lucide-react'
import { NavLink } from 'react-router'
import { cn } from '@/lib/utils'
import { Brand, OrgBlock } from '@/shell/Brand'
import { useMe } from '@/shell/me'
import { visibleNav } from '@/shell/nav'

/** Grouped navigation. Collapsed, it shows icons only; names stay available to screen readers and as tooltips. */
export function NavList({ collapsed = false, onNavigate }: { collapsed?: boolean; onNavigate?: () => void }) {
  const { can } = useMe()
  return (
    <nav aria-label="Main" className="flex-1 space-y-5 overflow-y-auto px-3 py-4">
      {visibleNav(can).map((group) => (
        <div key={group.label} className="space-y-1">
          <div className={cn('px-3 pb-1 text-[0.68rem] font-medium uppercase tracking-[0.16em] text-sidebar-foreground/70', collapsed && 'sr-only')}>{group.label}</div>
          {group.items.map(({ to, label, icon: Icon }) => (
            <NavLink
              key={to}
              to={to}
              end={to === '/'}
              title={collapsed ? label : undefined}
              onClick={onNavigate}
              className={({ isActive }) =>
                cn(
                  'group relative flex items-center gap-3 rounded-lg px-3 py-2 text-sm text-sidebar-foreground/75 outline-offset-0 transition-colors hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
                  collapsed && 'justify-center px-0',
                  isActive && 'bg-sidebar-accent text-sidebar-accent-foreground',
                )
              }
            >
              {({ isActive }) => (
                <>
                  <span aria-hidden className={cn('absolute inset-y-1.5 left-0 w-0.5 rounded-full bg-sidebar-primary opacity-0 transition-opacity', isActive && 'opacity-100')} />
                  <Icon className={cn('size-[1.125rem] shrink-0', isActive && 'text-sidebar-primary')} strokeWidth={1.6} aria-hidden />
                  <span className={cn(collapsed && 'sr-only')}>{label}</span>
                </>
              )}
            </NavLink>
          ))}
        </div>
      ))}
    </nav>
  )
}

export function Sidebar({ collapsed, onToggle }: { collapsed: boolean; onToggle: () => void }) {
  return (
    <aside className={cn('hidden shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground transition-[width] duration-200 md:flex', collapsed ? 'w-[4.5rem]' : 'w-64')}>
      <div className={cn('flex h-14 items-center border-b border-sidebar-border px-4', collapsed && 'justify-center px-0')}>
        <Brand collapsed={collapsed} />
      </div>
      <OrgBlock collapsed={collapsed} />
      <NavList collapsed={collapsed} />
      <button
        type="button"
        onClick={onToggle}
        aria-label={collapsed ? 'Expand navigation' : 'Collapse navigation'}
        className="flex h-11 items-center justify-center gap-2 border-t border-sidebar-border text-xs text-sidebar-foreground/75 hover:text-sidebar-foreground"
      >
        {collapsed ? <ChevronsRight className="size-4" aria-hidden /> : <><ChevronsLeft className="size-4" aria-hidden />Collapse</>}
      </button>
    </aside>
  )
}
