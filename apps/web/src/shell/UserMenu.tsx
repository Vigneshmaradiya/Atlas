import { KeyRound, LogOut } from 'lucide-react'
import { Link } from 'react-router'
import { useAuth } from '@/auth-context'
import { signOut } from '@/auth-client'
import { DropdownMenu, DropdownMenuContent, DropdownMenuGroup, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { useMe } from '@/shell/me'

const initials = (s: string) => s.split(/[^a-zA-Z]+/).filter(Boolean).slice(0, 2).map((p) => p[0].toUpperCase()).join('') || '?'

export function UserMenu() {
  const { user, mode } = useAuth()
  const { me } = useMe()
  const name = user?.profile.name ?? user?.profile.preferred_username ?? 'Account'
  const email = user?.profile.email ?? ''
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        className="grid size-8 place-items-center rounded-full bg-primary text-xs font-semibold text-primary-foreground outline-offset-2 hover:opacity-90"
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
        {mode === 'native' && <DropdownMenuItem render={<Link to="/account/security" />}><KeyRound className="size-4" aria-hidden />Password and sessions</DropdownMenuItem>}
        <DropdownMenuItem onClick={() => void signOut()}><LogOut className="size-4" aria-hidden />Sign out</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
