import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Copy } from 'lucide-react'
import { useMemo, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { SearchField } from '@/components/controls'
import { RowActions } from '@/components/row-actions'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn, SortState } from '@/components/data-grid/types'
import { StatusTabs } from '@/components/status-tabs'
import { EmptyState, PageHeader } from '@/components/page'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { AccessSummary } from './AccessSummary'
import { GuidePanel } from '@/components/guide'
import { users as guide } from '@/help/people'

type User = components['schemas']['UserRow']
type Role = components['schemas']['RoleRow']

/** Picks roles. Each role says what it allows, so an administrator knows what they are granting. */
function RolePicker({ roles, value, onChange }: { roles: Role[]; value: string[]; onChange: (ids: string[]) => void }) {
  return (
    <fieldset className="grid gap-2 sm:grid-cols-2">
      <legend className="col-span-full mb-1 text-sm font-medium">Roles</legend>
      {roles.map((r) => (
        <div key={r.id} className="flex items-start gap-3 rounded-dense border p-3 transition-colors hover:bg-accent/50 has-[:checked]:border-ring/70">
          <Checkbox id={`role-${r.id}`} aria-label={r.name} checked={value.includes(r.id)} onCheckedChange={(c) => onChange(c ? [...value, r.id] : value.filter((v) => v !== r.id))} />
          <Label htmlFor={`role-${r.id}`} className="grid cursor-pointer gap-0.5 font-normal">
            <span className="font-medium capitalize">{r.name}</span>
            <span className="text-xs text-muted-foreground">{r.permissions.length} permissions</span>
          </Label>
        </div>
      ))}
    </fieldset>
  )
}

/** Shows a one-time password. It is not kept anywhere, so closing this is the last chance to copy it. */
/** A one-time reset link (native sign-in): there is no email service, so the administrator hands it over. */
function LinkDialog({ who, link, onClose }: { who: string; link: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Reset link for {who}</DialogTitle>
          <DialogDescription>Send this link to them now. It works once, for 30 minutes, and replaces any earlier link. They choose their own password with it.</DialogDescription>
        </DialogHeader>
        <div className="flex items-center gap-2">
          <code aria-label="Reset link" className="flex-1 rounded-dense bg-muted px-3 py-2 font-mono text-xs break-all select-all">{link}</code>
          <Button variant="outline" onClick={() => void navigator.clipboard.writeText(link).then(() => setCopied(true))}>
            {copied ? <Check className="size-4" aria-hidden /> : <Copy className="size-4" aria-hidden />}{copied ? 'Copied' : 'Copy'}
          </Button>
        </div>
        <DialogFooter><Button onClick={onClose}>Done</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function PasswordDialog({ who, password, onClose }: { who: string; password: string; onClose: () => void }) {
  const [copied, setCopied] = useState(false)
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Temporary password for {who}</DialogTitle>
          <DialogDescription>Give this to them now. It is shown once and is not stored. They must choose their own password when they first sign in.</DialogDescription>
        </DialogHeader>
        <div className="flex items-center gap-2">
          <code aria-label="Temporary password" className="flex-1 rounded-dense bg-muted px-3 py-2 font-mono text-sm select-all">{password}</code>
          <Button variant="outline" onClick={() => void navigator.clipboard.writeText(password).then(() => setCopied(true))}>
            {copied ? <Check className="size-4" aria-hidden /> : <Copy className="size-4" aria-hidden />}{copied ? 'Copied' : 'Copy'}
          </Button>
        </div>
        <DialogFooter><Button onClick={onClose}>Done</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export default function Users() {
  const { me, can } = useMe()
  const qc = useQueryClient()
  const canWrite = can('user.write')
  const [q, setQ] = useState('')
  const [creating, setCreating] = useState(false)
  const [example, setExample] = useState(false) // the guide's example fills the Add user dialog
  const [editing, setEditing] = useState<User>()
  const [toggling, setToggling] = useState<User>()
  const [viewing, setViewing] = useState<User>()
  const [password, setPassword] = useState<{ who: string; value: string }>()
  const [linkFor, setLinkFor] = useState<{ who: string; value: string }>()
  const [view, setView] = useState('people') // 'people' or 'pending' (people who asked to join by email domain, ADR 0047)
  const pending = useQuery({ queryKey: ['join-requests'], enabled: canWrite, queryFn: () => ok(api.GET('/join-requests')) })

  const [tab, setTab] = useState('') // '', 'active' or 'inactive'
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const [sort, setSort] = useState<SortState>(null)
  const resetPage = <T,>(set: (v: T) => void) => (v: T) => { set(v); setOffset(0) }
  const users = useQuery({
    queryKey: ['users', q, tab, offset, limit, sort],
    placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/users', {
      params: { query: { q: q || undefined, active: tab === '' ? undefined : tab === 'active', limit, offset, sort: sort?.id, dir: sort ? (sort.desc ? 'desc' : 'asc') : undefined } },
    })),
  })
  const counts = users.data
  const tabs = [{ value: '', label: 'All', count: (counts?.active_count ?? 0) + (counts?.inactive_count ?? 0) },
    { value: 'active', label: 'Active', count: counts?.active_count ?? 0 }, { value: 'inactive', label: 'Deactivated', count: counts?.inactive_count ?? 0 }]
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')), enabled: canWrite || can('role.read') })
  const refresh = () => qc.invalidateQueries({ queryKey: ['users'] })

  const reset = useMutation({
    mutationFn: (u: User) => ok(api.POST('/users/{id}/reset-password', { params: { path: { id: u.id } } })),
    onSuccess: (r, u) => setPassword({ who: u.display_name ?? u.email ?? 'user', value: r.temporary_password }),
    onError: (e) => toast.error(e.message),
  })

  const resetLink = useMutation({
    mutationFn: (u: User) => ok(api.POST('/users/{id}/reset-link', { params: { path: { id: u.id } } })),
    onSuccess: (r, u) => setLinkFor({ who: u.display_name ?? u.email ?? 'user', value: r.link }),
    onError: (e) => toast.error(e.message),
  })

  const columns = useMemo<GridColumn<User>[]>(() => [
    { id: 'name', header: 'Name', sortable: true, value: (u) => u.display_name ?? u.email, render: (u) => <span className="font-medium">{u.display_name ?? u.email}{u.id === me?.user_id && <span className="ml-2 text-xs font-normal text-muted-foreground">you</span>}</span> },
    { id: 'email', header: 'Email', sortable: true, value: (u) => u.email },
    { id: 'roles', header: 'Roles', value: (u) => u.roles.join(', '), render: (u) => <span className="flex flex-wrap gap-1">{u.roles.length ? u.roles.map((r) => <Badge key={r} variant="neutral" className="capitalize">{r}</Badge>) : <span className="text-muted-foreground">None</span>}</span> },
    { id: 'status', header: 'Status', sortable: true, value: (u) => (u.active ? 'Active' : 'Deactivated'), render: (u) => <Badge variant={u.active ? 'success' : 'neutral'}>{u.active ? 'Active' : 'Deactivated'}</Badge> },
    { id: 'created', header: 'Added', kind: 'date', sortable: true, value: (u) => u.created_at },
    ...(can('role.read') ? [{
      id: 'access', header: 'Access', value: () => '', render: (u: User) => <Button variant="ghost" size="sm" aria-label={`View effective access for ${u.display_name ?? u.email}`} onClick={() => setViewing(u)}>View</Button>,
    } satisfies GridColumn<User>] : []),
    ...(canWrite ? [{
      id: 'actions', header: 'Actions', value: () => '', render: (u: User) => u.id === me?.user_id ? null : (
        <RowActions label={`Actions for ${u.display_name ?? u.email}`} actions={[
          { label: 'Change roles', onSelect: () => setEditing(u) },
          { label: 'Reset password', onSelect: () => reset.mutate(u), disabled: reset.isPending },
          { label: 'Copy reset link', onSelect: () => resetLink.mutate(u), disabled: resetLink.isPending },
          { label: u.active ? 'Deactivate' : 'Reactivate', onSelect: () => setToggling(u) },
        ]} />
      ),
    } satisfies GridColumn<User>] : []),
  ], [me?.user_id, canWrite, reset, resetLink, can])

  return (
    <div className="space-y-6">
      <PageHeader title="Users" description="People in your organisation and what each may do. Changes take effect immediately."
        actions={canWrite && <Button onClick={() => { setExample(false); setCreating(true) }}>Add user</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { setExample(true); setCreating(true) } : undefined} />
      {canWrite && <StatusTabs label="Users view" tabs={[{ value: 'people', label: 'People' }, { value: 'pending', label: 'Pending', count: pending.data?.length ?? 0 }]} value={view} onChange={setView} />}
      {view === 'pending' ? <PendingList /> : <DataGrid cards caption="Users" columns={columns} rows={users.data?.items} getRowId={(u) => u.id} loading={users.isFetching} error={users.error} onRetry={() => users.refetch()}
        sort={sort} onSortChange={resetPage(setSort)} page={users.data && { offset, limit, total: users.data.total }} onPageChange={setOffset} onLimitChange={resetPage(setLimit)}
        tabs={users.data && <StatusTabs label="User status" tabs={tabs} value={tab} onChange={resetPage(setTab)} />}
        empty={<EmptyState title="No users match" hint="Try a different search." />}
        toolbar={<SearchField label="Search users" placeholder="Search name or email" value={q} onSearch={resetPage(setQ)} />} />}

      {creating && roles.data && <CreateUser roles={roles.data} example={example} onClose={() => setCreating(false)}
        onCreated={(u, pw) => { setCreating(false); setPassword({ who: u.display_name ?? u.email ?? 'user', value: pw }); void refresh() }} />}
      {editing && roles.data && <EditRoles user={editing} roles={roles.data} onClose={() => setEditing(undefined)} onSaved={() => { setEditing(undefined); toast.success('Roles updated'); void refresh() }} />}
      {viewing && roles.data && <EffectiveAccess user={viewing} roles={roles.data} onClose={() => setViewing(undefined)} />}
      {toggling && <Toggle user={toggling} onClose={() => setToggling(undefined)} onDone={() => { setToggling(undefined); void refresh() }} />}
      {password && <PasswordDialog who={password.who} password={password.value} onClose={() => setPassword(undefined)} />}
      {linkFor && <LinkDialog who={linkFor.who} link={linkFor.value} onClose={() => setLinkFor(undefined)} />}
    </div>
  )
}

function CreateUser({ roles, example, onClose, onCreated }: { roles: Role[]; example: boolean; onClose: () => void; onCreated: (u: User, password: string) => void }) {
  const [name, setName] = useState(example ? 'Marta Keller' : '')
  const [email, setEmail] = useState(example ? 'marta@acme.example' : '')
  const [ids, setIds] = useState<string[]>(() => (example ? roles.filter((r) => r.name === 'storekeeper').map((r) => r.id) : []))
  const create = useMutation({
    mutationFn: () => ok(api.POST('/users', { body: { display_name: name, email, role_ids: ids } })),
    onSuccess: (r) => onCreated(r.user, r.temporary_password),
  })
  const submit = (e: FormEvent) => { e.preventDefault(); create.mutate() }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <form onSubmit={submit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>Add user</DialogTitle>
            <DialogDescription>They get a temporary password and choose their own at first sign-in.</DialogDescription>
          </DialogHeader>
          <div className="space-y-1.5"><Label htmlFor="u-name">Full name</Label><Input id="u-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required /></div>
          <div className="space-y-1.5"><Label htmlFor="u-email">Email</Label><Input id="u-email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} maxLength={254} required /></div>
          <RolePicker roles={roles} value={ids} onChange={setIds} />
          {create.error && <p role="alert" className="text-sm text-destructive">{create.error.message}</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>Cancel</Button>
            <Button type="submit" disabled={create.isPending || ids.length === 0}>Create user</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function EditRoles({ user, roles, onClose, onSaved }: { user: User; roles: Role[]; onClose: () => void; onSaved: () => void }) {
  const [ids, setIds] = useState(() => roles.filter((r) => user.roles.includes(r.name)).map((r) => r.id))
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/users/{id}/roles', { params: { path: { id: user.id } }, body: { role_ids: ids } })),
    onSuccess: onSaved,
  })
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Roles for {user.display_name ?? user.email}</DialogTitle>
          <DialogDescription>You can only grant roles whose permissions you hold yourself.</DialogDescription>
        </DialogHeader>
        <RolePicker roles={roles} value={ids} onChange={setIds} />
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>Cancel</Button>
          <Button disabled={save.isPending || ids.length === 0} onClick={() => save.mutate()}>Save roles</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** What this person sees, worked out from their roles' permissions and the modules switched on, and why anything is missing. */
function EffectiveAccess({ user, roles, onClose }: { user: User; roles: Role[]; onClose: () => void }) {
  const { me } = useMe()
  const permissions = [...new Set(roles.filter((r) => user.roles.includes(r.name)).flatMap((r) => r.permissions))]
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>Effective access for {user.display_name ?? user.email}</DialogTitle>
          <DialogDescription>Roles: {user.roles.join(', ') || 'none'}. Worked out from the roles' permissions; nothing here can be changed.</DialogDescription>
        </DialogHeader>
        <AccessSummary permissions={permissions} modules={me?.modules ?? []} showWhy />
        <DialogFooter><Button onClick={onClose}>Close</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function Toggle({ user, onClose, onDone }: { user: User; onClose: () => void; onDone: () => void }) {
  const next = !user.active
  const who = user.display_name ?? user.email
  const run = useMutation({
    mutationFn: () => ok(api.POST('/users/{id}/active', { params: { path: { id: user.id } }, body: { active: next } })),
    onSuccess: () => { toast.success(next ? `${who} can sign in again` : `${who} is deactivated`); onDone() },
    onError: (e) => { toast.error(e.message); onClose() },
  })
  return (
    <AlertDialog open onOpenChange={(o) => !o && onClose()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{next ? 'Reactivate' : 'Deactivate'} {who}?</AlertDialogTitle>
          <AlertDialogDescription>{next ? 'They will be able to sign in again with their roles.' : 'They lose access at once and are signed out. Their history stays in the audit trail. You can reactivate them later.'}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Cancel</AlertDialogCancel>
          <AlertDialogAction onClick={(e) => { e.preventDefault(); run.mutate() }} disabled={run.isPending}>{next ? 'Reactivate' : 'Deactivate'}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}

/** People who asked to join from the organisation's address. Approving makes the user with the default role. */
function PendingList() {
  const qc = useQueryClient()
  const list = useQuery({ queryKey: ['join-requests'], queryFn: () => ok(api.GET('/join-requests')) })
  const after = () => { void qc.invalidateQueries({ queryKey: ['join-requests'] }); void qc.invalidateQueries({ queryKey: ['users'] }) }
  const approve = useMutation({
    mutationFn: (id: string) => api.POST('/join-requests/{id}/approve', { params: { path: { id } } }).then((r) => { if (!r.response.ok) throw new Error((r.error as { error?: { message?: string } } | undefined)?.error?.message ?? 'Could not approve'); }),
    onSuccess: () => { toast.success('Approved: they can sign in now'); after() },
    onError: (e) => toast.error(e.message),
  })
  const reject = useMutation({
    mutationFn: (id: string) => api.POST('/join-requests/{id}/reject', { params: { path: { id } } }),
    onSuccess: () => { toast.success('Request declined'); after() },
  })
  if (!list.data?.length) return <EmptyState title="Nobody is waiting" hint="Requests appear here when someone asks to join from your organisation's address (Administration > Organisation sets who may)." />
  return (
    <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70" aria-label="Pending requests">
      {list.data.map((r) => (
        <li key={r.id} className="flex flex-wrap items-center gap-3 p-4">
          <div className="min-w-0 flex-1"><span className="font-medium">{r.display_name}</span><p className="text-sm text-muted-foreground">{r.email}</p></div>
          <Button size="sm" aria-label={`Approve ${r.email}`} disabled={approve.isPending} onClick={() => approve.mutate(r.id)}>Approve</Button>
          <Button size="sm" variant="outline" aria-label={`Decline ${r.email}`} disabled={reject.isPending} onClick={() => reject.mutate(r.id)}>Decline</Button>
        </li>
      ))}
    </ul>
  )
}
