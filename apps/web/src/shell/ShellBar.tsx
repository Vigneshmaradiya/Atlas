import { Menu, Search } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Breadcrumbs } from '@/shell/Breadcrumbs'
import { ThemeToggle } from '@/shell/ThemeToggle'
import { UserMenu } from '@/shell/UserMenu'

const mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

/** The top bar: menu (small screens), where you are, search, theme, account. */
export function ShellBar({ onMenu, onSearch }: { onMenu: () => void; onSearch: () => void }) {
  return (
    <div className="sticky top-0 z-30 flex h-14 items-center gap-3 border-b bg-background/85 px-4 backdrop-blur supports-[backdrop-filter]:bg-background/70 sm:px-6">
      <Button variant="ghost" size="icon" className="md:hidden" onClick={onMenu} aria-label="Open navigation"><Menu className="size-5" aria-hidden /></Button>
      <div className="min-w-0 flex-1"><Breadcrumbs /></div>
      <button
        type="button"
        onClick={onSearch}
        className="hidden h-9 w-64 items-center gap-2 rounded-lg border bg-card px-3 text-sm text-muted-foreground transition-colors hover:border-ring/50 sm:flex"
      >
        <Search className="size-4" aria-hidden />
        <span className="flex-1 text-left">Search…</span>
        <kbd className="rounded border bg-muted px-1.5 py-0.5 font-sans text-[0.68rem]">{mac ? '⌘' : 'Ctrl'} K</kbd>
      </button>
      <Button variant="ghost" size="icon" className="sm:hidden" onClick={onSearch} aria-label="Search"><Search className="size-4" aria-hidden /></Button>
      <ThemeToggle />
      <UserMenu />
    </div>
  )
}
