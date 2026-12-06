import { LogOut } from 'lucide-react'
import { useAuth, userManager } from '@/auth'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { useMe } from '@/shell/me'

const initials = (s: string) => s.split(/[^a-zA-Z]+/).filter(Boolean).slice(0, 2).map((p) => p[0].toUpperCase()).join('') || '?'

export function UserMenu() {
  const { user } = useAuth()
  const { me, can } = useMe()
  const name = user?.profile.name ?? user?.profile.preferred_username ?? 'Account'
  const email = user?.profile.email ?? ''
  const roleHint = can('purchase_order.approve') ? 'Approver' : can('purchase_order.write') ? 'Buyer' : 'Viewer'
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        className="grid size-8 place-items-center rounded-full bg-primary text-xs font-semibold text-primary-foreground outline-offset-2 hover:opacity-90"
      >
        <span aria-hidden>{initials(name)}</span>
        <span className="sr-only">Account menu for {name}</span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        <DropdownMenuLabel className="space-y-0.5 py-2">
          <div className="text-sm font-medium text-foreground">{name}</div>
          {email && <div className="text-xs font-normal text-muted-foreground">{email}</div>}
          <div className="pt-1 text-xs font-normal text-muted-foreground">{me?.tenant_name} · {roleHint}</div>
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => void userManager.signoutRedirect()}><LogOut className="size-4" aria-hidden />Sign out</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
