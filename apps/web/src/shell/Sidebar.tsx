import { useQuery } from '@tanstack/react-query'
import { ChevronRight, LayoutGrid } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { NavLink, useLocation } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { bumpUsage, mostUsed } from '@/lib/usage'
import { cn } from '@/lib/utils'
import { NAV } from '@/shell/nav'
import { useSpace } from '@/shell/space'
import { sectionsOf } from '@/shell/spaces'

/** Grouped navigation. Collapsed, it shows icons only; names stay available to screen readers and as tooltips. */
export function NavList({ collapsed = false, onNavigate }: { collapsed?: boolean; onNavigate?: () => void }) {
  const { active, access, setActive } = useSpace()
  const { pathname } = useLocation()
  // Sections fold to keep a long menu short: the one holding the current page is always open, the rest remember the user's choice.
  const [open, setOpen] = useState<Record<string, boolean>>(() => { try { return JSON.parse(localStorage.getItem('atlas.nav') ?? '{}') } catch { return {} } })
  const toggle = (label: string, now: boolean) => setOpen((o) => { const n = { ...o, [label]: !now }; localStorage.setItem('atlas.nav', JSON.stringify(n)); return n })
  // Home first, then only the sections of the active space (every section in the Overview).
  const groups = [NAV[0], ...sectionsOf(active, access.apps)]
  // The section the user opens most stays open by default; chosen once per page load so the menu does not jump while browsing.
  const [favourite] = useState(() => mostUsed(groups.map((g) => g.label).filter((l) => l !== 'Overview')))
  useEffect(() => {
    const here = groups.find((g) => g.label !== 'Overview' && g.items.some((i) => pathname === i.to || pathname.startsWith(`${i.to}/`)))
    if (here) bumpUsage(here.label)
    // eslint-disable-next-line react-hooks/exhaustive-deps -- counts a visit when the page changes, not when the menu is rebuilt
  }, [pathname])
  // A short window must not hide the current page: bring its item into view whenever the page changes.
  const nav = useRef<HTMLElement>(null)
  useEffect(() => { nav.current?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest' }) }, [pathname])
  return (
    <nav ref={nav} aria-label="Main" className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain scroll-pb-4 px-3 pt-2 pb-4">
      {groups.map((group, gi) => {
        const here = group.items.some((i) => (i.to === '/' ? pathname === '/' : pathname === i.to || pathname.startsWith(`${i.to}/`)))
        const expanded = collapsed || here || open['*'] === true || (open[group.label] ?? (gi === 0 || group.label === favourite || active !== 'all'))
        return (
        <div key={group.label} className="space-y-0.5">
          <button type="button" aria-expanded={expanded} onClick={() => toggle(group.label, expanded)} disabled={collapsed || here}
            className={cn('flex w-full items-center justify-between rounded-pill px-4 pb-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase hover:text-foreground disabled:hover:text-muted-foreground', collapsed && 'sr-only')}>
            {group.label}
            {!collapsed && <ChevronRight className={cn('size-3.5 transition-transform', expanded && 'rotate-90')} aria-hidden />}
          </button>
          {expanded && group.items.map(({ to, label, icon: Icon }) => (
            <NavLink
              key={to}
              to={to}
              end={to === '/' || group.items.some((o) => o.to.startsWith(`${to}/`))}
              title={collapsed ? label : undefined}
              onClick={onNavigate}
              className={({ isActive }) =>
                cn(
                  'group relative flex min-h-(--control-md) items-center gap-3 rounded-pill px-4 text-sm font-medium text-sidebar-foreground transition-[background-color,color,box-shadow,transform] hover:bg-sidebar-accent hover:shadow-soft',
                  collapsed && 'mx-auto size-(--control-md) justify-center px-0',
                  isActive && 'bg-sidebar-primary text-sidebar-primary-foreground shadow-soft hover:bg-sidebar-primary',
                )
              }
            >
              {() => (
                <>
                  <Icon className="size-[1.125rem] shrink-0" strokeWidth={1.75} aria-hidden />
                  <span className={cn(collapsed && 'sr-only')}>{label}</span>
                </>
              )}
            </NavLink>
          ))}
        </div>
        )
      })}
      {active !== 'all' && !collapsed && (
        <button type="button" onClick={() => setActive('all')} className="flex min-h-(--control-md) w-full items-center gap-3 rounded-pill px-4 text-sm font-medium text-muted-foreground transition-colors hover:bg-sidebar-accent hover:text-sidebar-accent-foreground">
          <LayoutGrid className="size-[1.125rem] shrink-0" strokeWidth={1.6} aria-hidden />All apps
        </button>
      )}
    </nav>
  )
}

/** The side navigation under the shell bar. Its own list scrolls, so the footer of a long menu is never pushed off screen. */
export function Sidebar({ collapsed }: { collapsed: boolean }) {
  // Which release is running (GET /version): the first thing to know when asking for help or checking an upgrade.
  const about = useQuery({ queryKey: ['version'], staleTime: 300_000, queryFn: () => ok(api.GET('/version')) })
  return (
    <aside className={cn('hidden min-h-0 shrink-0 flex-col pl-3 text-sidebar-foreground md:flex', collapsed ? 'w-[4.75rem]' : 'w-64')}>
      <NavList collapsed={collapsed} />
      {!collapsed && about.data && (
        <p className="px-5 py-2 text-xs text-muted-foreground" title={`Database schema ${about.data.schema_version ?? 'unknown'}`}>
          Atlas {about.data.version}{about.data.git_sha ? ` (${about.data.git_sha})` : ''}
        </p>
      )}
    </aside>
  )
}
