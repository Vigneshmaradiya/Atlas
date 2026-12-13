import { CircleHelp, LogOut, UserRound } from 'lucide-react'
import { Link } from 'react-router'
import { useAuth } from '@/auth-context'
import { signOut } from '@/auth-client'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { useMe } from '@/shell/me'

const initials = (s: string) => s.split(/[^a-zA-Z]+/).filter(Boolean).slice(0, 2).map((p) => p[0].toUpperCase()).join('') || '?'

export function UserMenu() {
  const { user } = useAuth()
  const { me } = useMe()
  const name = me?.display_name ?? user?.profile.name ?? user?.profile.preferred_username ?? 'Account'
  const email = user?.profile.email ?? ''
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        className="grid size-(--control-md) place-items-center rounded-full bg-[#ffd9a8] text-sm font-semibold text-[#1b1405] shadow-soft ring-2 ring-card transition-transform outline-offset-2 hover:-translate-y-px"
      >
        <span aria-hidden>{initials(name)}</span>
        <span className="sr-only">Account menu for {name}</span>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        <DropdownMenuGroup>
          <DropdownMenuLabel className="space-y-0.5 py-2">
            <div className="text-sm font-medium text-foreground">{name}</div>
            {email && <div className="text-xs font-normal text-muted-foreground">{email}</div>}
          </DropdownMenuLabel>
        </DropdownMenuGroup>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 px-1.5 pb-2 text-xs">
          <dt className="text-muted-foreground">Organisation</dt><dd className="truncate text-right font-medium">{me?.tenant_name ?? '…'}</dd>
          <dt className="text-muted-foreground">Roles</dt><dd className="truncate text-right font-medium capitalize">{me ? me.roles.join(', ') || 'None' : '…'}</dd>
        </dl>
        <DropdownMenuSeparator />
        <DropdownMenuItem render={<Link to="/account" />}><UserRound className="size-4" aria-hidden />Profile</DropdownMenuItem>
        <DropdownMenuItem render={<Link to="/help" />}><CircleHelp className="size-4" aria-hidden />Help</DropdownMenuItem>
        <DropdownMenuItem onClick={() => void signOut()}><LogOut className="size-4" aria-hidden />Sign out</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
