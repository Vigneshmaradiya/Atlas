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
    <Button variant="secondary" size="icon" className="relative" render={<Link to="/approvals" />} aria-label={n > 0 ? `${n} waiting in your inbox` : 'Inbox'}>
      <Inbox className="size-[1.125rem]" aria-hidden />
      {n > 0 && <span aria-hidden className="absolute -top-1 -right-1 grid min-w-5 place-items-center rounded-full bg-destructive px-1 text-[0.65rem] leading-5 font-semibold text-background tabular-nums ring-2 ring-background">{n}</span>}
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
    <OptionSelect label="Space" className="min-w-28 max-sm:pl-3 max-sm:pr-2 sm:min-w-36 border-transparent bg-primary pr-4 font-semibold text-primary-foreground shadow-soft hover:border-transparent hover:bg-primary/85 [&_svg]:text-primary-foreground" value={active} options={options}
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
    <header className="z-30 flex h-18 shrink-0 items-center gap-1.5 px-3 sm:gap-3 sm:px-6">
      <Button variant="secondary" size="icon" className="md:hidden" onClick={onMenu} aria-label="Open navigation"><Menu className="size-5" aria-hidden /></Button>
      <Button variant="secondary" size="icon" className="hidden md:inline-flex" onClick={onToggle} aria-label={collapsed ? 'Expand navigation' : 'Collapse navigation'}>
        {collapsed ? <PanelLeftOpen className="size-[1.125rem]" aria-hidden /> : <PanelLeftClose className="size-[1.125rem]" aria-hidden />}
      </Button>
      <Link to="/" aria-label="Atlas home" className="hidden rounded-pill outline-offset-4 sm:block"><Brand /></Link>
      {me && <span className="hidden h-(--control-md) items-center rounded-pill bg-card/70 px-4 text-sm font-medium text-foreground shadow-soft xl:flex"><span className="sr-only">Organisation </span>{me.tenant_name}</span>}
      <SpaceSwitcher />
      {showLogo && logo && <img src={logo} alt="" className="hidden h-7 max-w-28 object-contain sm:block" />}
      <button
        type="button"
        onClick={onSearch}
        className="mx-auto hidden h-(--control-md) w-full max-w-md items-center gap-2.5 rounded-pill bg-card px-5 text-sm text-muted-foreground shadow-field ring-1 ring-border/70 transition-colors hover:text-foreground sm:flex"
      >
        <Search className="size-4" aria-hidden />
        <span className="flex-1 truncate whitespace-nowrap text-left">Search documents, suppliers and pages</span>
        <kbd className="rounded-pill bg-muted px-2 py-0.5 font-sans text-xs">{mac ? '⌘' : 'Ctrl'} K</kbd>
      </button>
      <div className="ml-auto flex shrink-0 items-center gap-1.5 sm:ml-0 sm:gap-2">
        <Button variant="secondary" size="icon" className="sm:hidden" onClick={onSearch} aria-label="Search"><Search className="size-4" aria-hidden /></Button>
        <span className="hidden sm:contents"><AskAtlas /></span>
        <InboxLink />
        <NotificationBell />
        <span className="hidden sm:contents"><ThemeToggle /></span>
        <span className="sm:ml-1"><UserMenu /></span>
      </div>
    </header>
  )
}
