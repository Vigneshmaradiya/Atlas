import { useEffect, useRef, useState } from 'react'
import { Outlet, useLocation } from 'react-router'
import { Sheet, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet'
import { Toaster } from '@/components/ui/sonner'
import { Brand, OrgBlock } from '@/shell/Brand'
import { Breadcrumbs } from '@/shell/Breadcrumbs'
import { CommandPalette } from '@/shell/CommandPalette'
import { ShellBar } from '@/shell/ShellBar'
import { NavList, Sidebar } from '@/shell/Sidebar'
import { SpaceProvider } from '@/shell/SpaceProvider'

const KEY = 'atlas-nav-collapsed'

export function AppShell() {
  const { pathname } = useLocation()
  const main = useRef<HTMLElement>(null)
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem(KEY) === '1')
  const [mobile, setMobile] = useState(false)
  const [palette, setPalette] = useState(false)

  // Ctrl/Cmd+K opens search from anywhere.
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); setPalette((o) => !o) }
    }
    window.addEventListener('keydown', h)
    return () => window.removeEventListener('keydown', h)
  }, [])
  // After navigating, move focus to the content so keyboard and screen-reader users start at the new page.
  useEffect(() => { main.current?.focus({ preventScroll: true }); main.current?.scrollTo({ top: 0 }) }, [pathname])

  const toggle = () => setCollapsed((c) => { localStorage.setItem(KEY, c ? '0' : '1'); return !c })
  return (
    <SpaceProvider>
    <div className="fixed inset-0 flex flex-col bg-background">
      <a href="#main" className="sr-only z-50 rounded-md bg-primary px-3 py-2 text-primary-foreground focus:not-sr-only focus:fixed focus:left-3 focus:top-3">Skip to content</a>
      <ShellBar collapsed={collapsed} onToggle={toggle} onMenu={() => setMobile(true)} onSearch={() => setPalette(true)} />
      <div className="flex min-h-0 flex-1">
        <Sidebar collapsed={collapsed} />
        <Sheet open={mobile} onOpenChange={setMobile}>
          <SheetContent side="left" className="w-72 gap-0 border-sidebar-border bg-sidebar p-0 text-sidebar-foreground sm:max-w-72">
            <SheetTitle className="sr-only">Navigation</SheetTitle>
            <SheetDescription className="sr-only">Pages you can open</SheetDescription>
            <div className="flex h-[3.25rem] items-center border-b border-sidebar-border px-4"><Brand /></div>
            <OrgBlock />
            <NavList onNavigate={() => setMobile(false)} />
          </SheetContent>
        </Sheet>
        <main id="main" ref={main} tabIndex={-1} className="min-w-0 flex-1 overflow-y-auto overscroll-contain outline-none">
          <div className="mx-auto w-full max-w-7xl space-y-5 p-4 sm:px-6 sm:py-5 lg:px-8"><Breadcrumbs /><Outlet /></div>
        </main>
      </div>
      <CommandPalette open={palette} onOpenChange={setPalette} />
      <Toaster position="bottom-right" />
    </div>
    </SpaceProvider>
  )
}
