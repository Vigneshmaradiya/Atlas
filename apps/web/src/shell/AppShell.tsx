import { useEffect, useRef, useState } from 'react'
import { Outlet, useLocation } from 'react-router'
import { PageEntrance } from '@/components/page-entrance'
import { Sheet, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet'
import { Toaster } from '@/components/ui/sonner'
import { Brand, OrgBlock } from '@/shell/Brand'
import { Breadcrumbs } from '@/shell/Breadcrumbs'
import { CommandPalette } from '@/shell/CommandPalette'
import { DemoBanner } from '@/shell/DemoBanner'
import { UnreachableBanner } from '@/shell/UnreachableBanner'
import { Splash } from '@/shell/Gate'
import { useMe } from '@/shell/me'
import { ShellBar } from '@/shell/ShellBar'
import { NavList, Sidebar } from '@/shell/Sidebar'
import { RecordTitleProvider } from '@/shell/record-title'
import { SpaceProvider } from '@/shell/SpaceProvider'
import { useScrollToAnchor } from '@/shell/useScrollToAnchor'

const KEY = 'atlas-nav-collapsed'

export function AppShell() {
  const { pathname } = useLocation()
  const main = useRef<HTMLElement>(null)
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(KEY) === '1')
  const [mobile, setMobile] = useState(false)
  const [palette, setPalette] = useState(false)
  const { loading: meLoading } = useMe() // the demo banner depends on it: draw the shell once, with the banner already in place

  // Ctrl/Cmd+K opens search from anywhere.
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); setPalette((o) => !o) }
    }
    window.addEventListener('keydown', h)
    return () => window.removeEventListener('keydown', h)
  }, [])
  // After navigating, move focus to the content so keyboard and screen-reader users start at the new page.
  useEffect(() => { main.current?.focus({ preventScroll: true }); main.current?.scrollTo({ top: 0 }) }, [pathname, meLoading])

  useScrollToAnchor()

  if (meLoading) return <Splash />
  const toggle = () => setCollapsed((c) => { localStorage.setItem(KEY, c ? '0' : '1'); return !c })
  return (
    <SpaceProvider>
    <div className="fixed inset-0 flex flex-col">
      <a href="#main" className="sr-only z-50 rounded-pill bg-primary px-5 py-3 text-sm font-semibold text-primary-foreground focus:not-sr-only focus:fixed focus:left-3 focus:top-3">Skip to content</a>
      <UnreachableBanner />
      <DemoBanner />
      <ShellBar collapsed={collapsed} onToggle={toggle} onMenu={() => setMobile(true)} onSearch={() => setPalette(true)} />
      <div className="flex min-h-0 flex-1">
        <Sidebar collapsed={collapsed} />
        <Sheet open={mobile} onOpenChange={setMobile}>
          <SheetContent side="left" className="w-72 gap-0 border-sidebar-border bg-popover p-0 text-sidebar-foreground sm:max-w-72">
            <SheetTitle className="sr-only">Navigation</SheetTitle>
            <SheetDescription className="sr-only">Pages you can open</SheetDescription>
            <div className="flex h-18 items-center px-5"><Brand /></div>
            <OrgBlock />
            <NavList onNavigate={() => setMobile(false)} />
          </SheetContent>
        </Sheet>
        <main id="main" ref={main} tabIndex={-1} className="min-w-0 flex-1 overflow-y-auto overscroll-contain px-3 pb-3 outline-none sm:px-4 sm:pb-4">
          <div className="mx-auto min-h-full w-full max-w-[96rem] space-y-6 rounded-panel bg-panel p-4 shadow-soft ring-1 ring-white/60 sm:p-6 lg:p-8 dark:ring-white/5"><RecordTitleProvider><Breadcrumbs /><PageEntrance key={pathname}><Outlet /></PageEntrance></RecordTitleProvider></div>
        </main>
      </div>
      <CommandPalette open={palette} onOpenChange={setPalette} />
      <Toaster position="bottom-right" />
    </div>
    </SpaceProvider>
  )
}
