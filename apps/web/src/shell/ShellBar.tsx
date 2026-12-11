import { OptionSelect } from '@/components/controls'
import { useQuery } from '@tanstack/react-query'
import { Inbox, Menu, PanelLeftClose, PanelLeftOpen, Search } from 'lucide-react'
import { Link, useNavigate } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { useBranding, useLogoUrl } from '@/lib/branding'
import { AskAtlas } from '@/shell/AskAtlas'
import { Brand } from '@/shell/Brand'
import { useMe } from '@/shell/me'
import { NotificationBell } from '@/shell/NotificationBell'
import { useSpace } from '@/shell/space'
import { spaceById } from '@/shell/spaces'
import { ThemeToggle } from '@/shell/ThemeToggle'
import { UserMenu } from '@/shell/UserMenu'

const mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

/** The bell: orders waiting for the signed-in approver's decision, one tap from anywhere. Only approvers get one. */
function InboxLink() {
  const { can } = useMe()
  const approver = can('purchase_order.approve')
  const inbox = useQuery({ queryKey: ['approvals-inbox', 'count'], enabled: approver, refetchInterval: 60_000,
    queryFn: async () => (await ok(api.GET('/approvals/inbox', { params: { query: { limit: 1 } } }))).total })
  if (!approver) return null
  const n = inbox.data ?? 0
  return (
    <Button variant="ghost" size="icon" className="relative" render={<Link to="/approvals" />} aria-label={n > 0 ? `${n} waiting in your inbox` : 'Inbox'}>
      <Inbox className="size-[1.125rem]" aria-hidden />
      {n > 0 && <span aria-hidden className="absolute -top-0.5 -right-1 grid min-w-4 place-items-center rounded-full bg-destructive px-1 text-[0.65rem] leading-4 font-semibold text-background tabular-nums">{n}</span>}
    </Button>
  )
}

/** Switches the work area. Overview is Home with everything. Options only exist in the page while the list is open. */
function SpaceSwitcher() {
  const { access, active, setActive } = useSpace()
  const navigate = useNavigate()
  if (access.spaces.length < 2) return null
  const options = [{ value: 'all', label: 'Overview' }, ...access.spaces.map((id) => ({ value: id, label: spaceById(id)?.label ?? id }))]
  return (
    <OptionSelect label="Space" className="h-8 min-w-32" value={active} options={options}
      onChange={(v) => { setActive(v as typeof active); void navigate('/') }} />
  )
}

/**
 * The top bar, across the whole window as in SAP Fiori: the navigation toggle, the product and the organisation on the
 * left, search in the middle, the inbox, theme and account on the right.
 */
export function ShellBar({ collapsed, onToggle, onMenu, onSearch }: { collapsed: boolean; onToggle: () => void; onMenu: () => void; onSearch: () => void }) {
  const { me } = useMe()
  const showLogo = useBranding().data?.show_logo_in_shell
  const logo = useLogoUrl()
  return (
    <header className="z-30 flex h-[3.25rem] shrink-0 items-center gap-2 bg-card px-3 shadow-[inset_0_-1px_0_var(--border)] sm:px-4">
      <Button variant="ghost" size="icon" className="md:hidden" onClick={onMenu} aria-label="Open navigation"><Menu className="size-5" aria-hidden /></Button>
      <Button variant="ghost" size="icon" className="hidden md:inline-flex" onClick={onToggle} aria-label={collapsed ? 'Expand navigation' : 'Collapse navigation'}>
        {collapsed ? <PanelLeftOpen className="size-[1.125rem]" aria-hidden /> : <PanelLeftClose className="size-[1.125rem]" aria-hidden />}
      </Button>
      <Link to="/" aria-label="Atlas home" className="rounded-md outline-offset-4"><Brand /></Link>
      {me && <span className="ml-1 hidden h-5 items-center border-l pl-3 text-sm text-muted-foreground lg:flex"><span className="sr-only">Organisation </span>{me.tenant_name}</span>}
      <SpaceSwitcher />
      {showLogo && logo && <img src={logo} alt="" className="hidden h-7 max-w-28 object-contain sm:block" />}
      <button
        type="button"
        onClick={onSearch}
        className="mx-auto hidden h-8 w-full max-w-md items-center gap-2 rounded-full bg-muted px-3.5 text-sm text-muted-foreground transition-colors hover:bg-accent sm:flex"
      >
        <Search className="size-4" aria-hidden />
        <span className="flex-1 truncate whitespace-nowrap text-left">Search documents, suppliers and pages</span>
        <kbd className="font-sans text-xs">{mac ? '⌘' : 'Ctrl'} K</kbd>
      </button>
      <div className="ml-auto flex items-center gap-1 sm:ml-0">
        <Button variant="ghost" size="icon" className="sm:hidden" onClick={onSearch} aria-label="Search"><Search className="size-4" aria-hidden /></Button>
        <AskAtlas />
        <InboxLink />
        <NotificationBell />
        <ThemeToggle />
        <span className="ml-1"><UserMenu /></span>
      </div>
    </header>
  )
}
