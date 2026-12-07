import { NavLink } from 'react-router'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'
import { visibleNav } from '@/shell/nav'

/** Grouped navigation. Collapsed, it shows icons only; names stay available to screen readers and as tooltips. */
export function NavList({ collapsed = false, onNavigate }: { collapsed?: boolean; onNavigate?: () => void }) {
  const { can } = useMe()
  return (
    <nav aria-label="Main" className="min-h-0 flex-1 space-y-4 overflow-y-auto px-2.5 py-3">
      {visibleNav(can).map((group) => (
        <div key={group.label} className="space-y-0.5">
          <div className={cn('px-3 pb-1 text-xs font-medium text-sidebar-foreground/60', collapsed && 'sr-only')}>{group.label}</div>
          {group.items.map(({ to, label, icon: Icon }) => (
            <NavLink
              key={to}
              to={to}
              end={to === '/'}
              title={collapsed ? label : undefined}
              onClick={onNavigate}
              className={({ isActive }) =>
                cn(
                  'group relative flex items-center gap-3 rounded-md px-3 py-1.5 text-sm text-sidebar-foreground/75 outline-offset-0 transition-colors hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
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

/** The side navigation under the shell bar. Its own list scrolls, so the footer of a long menu is never pushed off screen. */
export function Sidebar({ collapsed }: { collapsed: boolean }) {
  return (
    <aside className={cn('hidden shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground md:flex', collapsed ? 'w-[3.75rem]' : 'w-60')}>
      <NavList collapsed={collapsed} />
    </aside>
  )
}
