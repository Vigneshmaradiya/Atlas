import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, PageHeader } from '@/components/page'
import { RowActions } from '@/components/row-actions'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { accessFor, spaceById } from '@/shell/spaces'
import { AccessSummary } from './AccessSummary'
import { GuidePanel, HelpHint } from '@/components/guide'
import { roles as guide } from '@/help/people'
import { OptionSelect } from '@/components/controls'

type Role = components['schemas']['RoleRow']
type Draft = { id?: string; name: string; permissions: string[] }

const pretty = (s: string) => s.replace(/_/g, ' ').replace(/^./, (c) => c.toUpperCase())

/** Permission codes grouped by what they act on (the part before the dot), each group's actions after it. */
function PermissionPicker({ catalogue, held, value, onChange }: { catalogue: string[]; held: Set<string>; value: string[]; onChange: (p: string[]) => void }) {
  const groups = useMemo(() => {
    const m = new Map<string, string[]>()
    for (const code of catalogue) m.set(code.split('.')[0], [...(m.get(code.split('.')[0]) ?? []), code])
    return [...m.entries()]
  }, [catalogue])
  const toggle = (code: string, on: boolean) => onChange(on ? [...value, code] : value.filter((c) => c !== code))
  return (
    <fieldset className="space-y-3">
      <legend className="mb-1 text-sm font-medium">Permissions</legend>
      <div className="grid max-h-[50vh] gap-3 overflow-y-auto pr-1 sm:grid-cols-2">
        {groups.map(([group, codes]) => (
          <div key={group} className="rounded-dense border p-3">
            <div className="mb-2 text-sm font-medium">{pretty(group)}</div>
            <div className="space-y-1.5">
              {codes.map((code) => (
                <div key={code} className="flex items-center gap-2">
                  <Checkbox id={`perm-${code}`} aria-label={code} disabled={!held.has(code)} checked={value.includes(code)} onCheckedChange={(c) => toggle(code, !!c)} />
                  <Label htmlFor={`perm-${code}`} className="font-normal">{pretty(code.split('.')[1])}</Label>
                </div>
              ))}
            </div>
          </div>
        ))}
      </div>
      <p className="text-xs text-muted-foreground">You can only include permissions you hold yourself.</p>
    </fieldset>
  )
}

export default function Roles() {
  const qc = useQueryClient()
  const { can, me } = useMe()
  const canWrite = can('role.write')
  const [draft, setDraft] = useState<Draft>()
  const [deleting, setDeleting] = useState<Role>()
  const [seen, setSeen] = useState('')
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')) })
  const catalogue = useQuery({ queryKey: ['permissions'], queryFn: () => ok(api.GET('/permissions')), enabled: canWrite })
  const held = useMemo(() => new Set(me?.permissions ?? []), [me])
  const refresh = () => qc.invalidateQueries({ queryKey: ['roles'] })

  const save = useMutation({
    mutationFn: (d: Draft) => d.id
      ? done(api.PUT('/roles/{id}', { params: { path: { id: d.id } }, body: { name: d.name, permissions: d.permissions } }))
      : done(api.POST('/roles', { body: { name: d.name, permissions: d.permissions } })),
    onSuccess: (_, d) => { toast.success(`${d.name} saved`); setDraft(undefined); return refresh() },
  })
  const remove = useMutation({
    mutationFn: (r: Role) => done(api.DELETE('/roles/{id}', { params: { path: { id: r.id } } })),
    onSuccess: (_, r) => { toast.success(`${r.name} deleted`); setDeleting(undefined); return refresh() },
    onError: (e) => { toast.error(e.message); setDeleting(undefined) },
  })

  const spacesOf = (r: Role) => { const held = new Set(r.permissions); return accessFor((p) => held.has(p), () => true).spaces } // the areas of the app this role can open
  const mostPermissions = Math.max(0, ...(roles.data ?? []).map((r) => r.permissions.length))
  const columns = useMemo<GridColumn<Role>[]>(() => [
    { id: 'name', header: 'Role', sortable: true, value: (r) => r.name, render: (r) => (
      <span className="flex items-center gap-2 font-medium"><span className="inline-block first-letter:uppercase">{r.name}</span>{r.standard && <><Badge variant="neutral">Built in</Badge><HelpHint label={`Why can't I edit ${r.name}?`}>Built-in roles cannot be edited or deleted, so every organisation keeps the same safe starting set. Open the row menu and choose Duplicate to make a copy you can change.</HelpHint></>}</span>) },
    { id: 'count', header: 'Share of all permissions', kind: 'number', sortable: true, value: (r) => r.permissions.length, render: (r) => (
      <span className="flex min-w-40 items-center gap-3">
        <span className="h-2 w-24 overflow-hidden rounded-full bg-muted" role="presentation"><span className="block h-full rounded-full bg-chart-1" style={{ width: `${(r.permissions.length / Math.max(1, mostPermissions)) * 100}%` }} /></span>
        <span className="font-semibold tabular-nums">{r.permissions.length}</span>
      </span>) },
    { id: 'summary', header: 'Works in', value: (r) => spacesOf(r).map((id) => spaceById(id)?.label ?? id).join(', '), render: (r) => (
      <span className="flex flex-wrap gap-1.5 py-1">
        {spacesOf(r).map((id) => <span key={id} className="rounded-pill bg-muted px-2.5 py-1 text-xs font-medium">{spaceById(id)?.label ?? id}</span>)}
      </span>) },
    ...(canWrite ? [{ id: 'actions', header: 'Actions', value: () => '', render: (r: Role) => (
      <RowActions label={`Actions for ${r.name}`} actions={[
        { label: 'Duplicate', onSelect: () => { save.reset(); setDraft({ name: `${r.name} copy`, permissions: r.permissions.filter((p) => held.has(p)) }) } },
        ...(r.standard ? [] : [
          { label: 'Edit', onSelect: () => { save.reset(); setDraft({ id: r.id, name: r.name, permissions: r.permissions }) } },
          { label: 'Delete', onSelect: () => setDeleting(r) },
        ]),
      ]} />) } satisfies GridColumn<Role>] : []),
  ], [canWrite, held, save, mostPermissions])

  return (
    <div className="space-y-6">
      <PageHeader title="Roles" description="What each role may do. Built-in roles cannot be changed; duplicate one to start a custom role."
        actions={canWrite && <Button onClick={() => { save.reset(); setDraft({ name: '', permissions: [] }) }}>New role</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { save.reset(); const buyer = roles.data?.find((r) => r.name === 'buyer'); setDraft({ name: 'Buyer who receives goods', permissions: [...new Set([...(buyer?.permissions ?? []), 'goods_receipt.write'])].filter((p) => held.has(p)) }) } : undefined} />
      <DataGrid cards caption="Roles" columns={columns} rows={roles.data} getRowId={(r) => r.id} loading={roles.isFetching} error={roles.error} onRetry={() => roles.refetch()}
        columnPicker={false} empty={<EmptyState title="No roles" />} />
      {roles.data && roles.data.length > 0 && (() => {
        const role = roles.data.find((r) => r.id === seen) ?? roles.data[0]
        return (
          <section aria-label="What this role sees" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="text-sm font-semibold">What this role sees</h2>
              <Label className="flex items-center gap-2 font-normal">Role
                <OptionSelect label="Role" className="capitalize" value={role.id} onChange={setSeen} options={roles.data.map((r) => ({ value: r.id, label: r.name }))} />
              </Label>
            </div>
            <AccessSummary permissions={role.permissions} modules={me?.modules ?? []} />
          </section>
        )
      })()}
      <FormDialog title={draft?.id ? 'Edit role' : 'New role'} description="A role is a set of permissions you can give to people on the Users page." open={!!draft} onOpenChange={(o) => !o && setDraft(undefined)}
        onSubmit={() => draft && save.mutate(draft)} pending={save.isPending} error={save.error} submitLabel="Save role" disabled={!draft?.name.trim() || draft?.permissions.length === 0} wide>
        {draft && (<>
          <Field label="Name" htmlFor="role-name"><Input id="role-name" value={draft.name} maxLength={60} required onChange={(e) => setDraft({ ...draft, name: e.target.value })} /></Field>
          <PermissionPicker catalogue={catalogue.data ?? []} held={held} value={draft.permissions} onChange={(permissions) => setDraft({ ...draft, permissions })} />
        </>)}
      </FormDialog>
      <AlertDialog open={!!deleting} onOpenChange={(o) => !o && setDeleting(undefined)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {deleting?.name}?</AlertDialogTitle>
            <AlertDialogDescription>This cannot be undone. A role that people still hold cannot be deleted.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); if (deleting) remove.mutate(deleting) }} disabled={remove.isPending}>Delete role</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
