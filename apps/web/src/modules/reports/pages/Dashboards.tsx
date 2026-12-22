import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Home, Pencil, Plus, RefreshCw, Trash2, X } from 'lucide-react'
import { useState } from 'react'
import { useSearchParams } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, ErrorState, PageHeader } from '@/components/page'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { cn } from 'cn'
import { ReportTile } from '../PinnedReports'

type Dash = components['schemas']['Dashboard']
type Detail = components['schemas']['DashboardDetail']
type Def = components['schemas']['ReportRequest']

const MAX_TILES = 12

/** Create or edit: name, who it is shared with, and which saved reports are tiles (in the order they were picked). */
function EditDialog({ open, onOpenChange, current }: { open: boolean; onOpenChange: (o: boolean) => void; current?: Detail }) {
  const qc = useQueryClient()
  const [, setParams] = useSearchParams()
  const roles = useQuery({ queryKey: ['dashboard-roles'], enabled: open, queryFn: () => ok(api.GET('/dashboards/roles')) })
  const reports = useQuery({ queryKey: ['saved-reports'], enabled: open, queryFn: () => ok(api.GET('/saved-reports')) })
  const [name, setName] = useState('')
  const [role, setRole] = useState('')
  const [ids, setIds] = useState<string[]>([])
  const [wasOpen, setWasOpen] = useState(false)
  if (open !== wasOpen) { setWasOpen(open); if (open) { setName(current?.dashboard.name ?? ''); setRole(current?.dashboard.shared_role_id ?? ''); setIds(current?.tiles.map((t) => t.report_id) ?? []) } }
  const save = useMutation({
    mutationFn: () => {
      const body = { name, shared_role_id: role || null, report_ids: ids }
      return current ? ok(api.PUT('/dashboards/{id}', { params: { path: { id: current.dashboard.id } }, body })) : ok(api.POST('/dashboards', { body }))
    },
    onSuccess: (d) => { toast.success('Dashboard saved'); onOpenChange(false); setParams({ d: d.dashboard.id }); void qc.invalidateQueries({ queryKey: ['dashboards'] }); void qc.invalidateQueries({ queryKey: ['dashboard'] }); void qc.invalidateQueries({ queryKey: ['home-dashboard'] }) },
  })
  return (
    <FormDialog title={current ? 'Edit dashboard' : 'New dashboard'} description="Tiles run as whoever opens the dashboard, so sharing never shows anyone data they may not read." open={open} onOpenChange={onOpenChange}
      onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel="Save">
      <Field label="Name" htmlFor="db-name"><Input id="db-name" required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} /></Field>
      <Field label="Share with" hint="Members of this role can open the dashboard.">
        <OptionSelect label="Share with" value={role} onChange={setRole} className="w-full" options={[{ value: '', label: 'Only me' }, ...(roles.data ?? []).map((r) => ({ value: r.id, label: r.name }))]} />
      </Field>
      <fieldset className="space-y-2">
        <legend className="text-sm font-medium">Tiles <span className="font-normal text-muted-foreground">(saved reports, up to {MAX_TILES})</span></legend>
        {reports.isPending ? <Skeleton className="h-16 w-full" /> : reports.data?.length === 0 ? <p className="text-sm text-muted-foreground">No saved reports yet. Save one in Reports, or pin an answer from Ask Atlas.</p> : (
          <ul className="max-h-56 space-y-1.5 overflow-y-auto">
            {reports.data?.map((r) => (
              <li key={r.id}>
                <label htmlFor={`db-r-${r.id}`} className="flex items-center gap-2 text-sm">
                  <Checkbox id={`db-r-${r.id}`} checked={ids.includes(r.id)} disabled={!ids.includes(r.id) && ids.length >= MAX_TILES}
                    onCheckedChange={(v) => setIds(v ? [...ids, r.id] : ids.filter((x) => x !== r.id))} />{r.name}
                </label>
              </li>
            ))}
          </ul>
        )}
      </fieldset>
    </FormDialog>
  )
}

function Board({ id }: { id: string }) {
  const { can } = useMe()
  const qc = useQueryClient()
  const [editing, setEditing] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const q = useQuery({ queryKey: ['dashboard', id], queryFn: () => ok(api.GET('/dashboards/{id}', { params: { path: { id } } })) })
  const refreshLists = () => { void qc.invalidateQueries({ queryKey: ['dashboards'] }); void qc.invalidateQueries({ queryKey: ['dashboard'] }); void qc.invalidateQueries({ queryKey: ['home-dashboard'] }) }
  const home = useMutation({
    mutationFn: (on: boolean) => done(on ? api.PUT('/dashboards/{id}/home', { params: { path: { id } } }) : api.DELETE('/dashboards/{id}/home', { params: { path: { id } } })),
    onSuccess: (_, on) => { toast.success(on ? 'This is now your Home dashboard' : 'Removed from Home'); refreshLists() },
    onError: (e) => toast.error(e.message),
  })
  const drop = useMutation({
    mutationFn: (reportId: string) => ok(api.PUT('/dashboards/{id}', { params: { path: { id } }, body: { name: q.data!.dashboard.name, shared_role_id: q.data!.dashboard.shared_role_id, report_ids: q.data!.tiles.map((t) => t.report_id).filter((r) => r !== reportId) } })),
    onSuccess: refreshLists, onError: (e) => toast.error(e.message),
  })
  const [, setParams] = useSearchParams()
  const remove = useMutation({
    mutationFn: () => done(api.DELETE('/dashboards/{id}', { params: { path: { id } } })),
    onSuccess: () => { toast.success('Dashboard deleted'); setParams({}); refreshLists() },
    onError: (e) => toast.error(e.message),
  })
  if (q.isPending) return <div role="status" aria-label="Loading dashboard" className="grid gap-6 lg:grid-cols-2"><Skeleton className="h-48" /><Skeleton className="h-48" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => void q.refetch()} />
  const { dashboard: d, tiles } = q.data
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 className="truncate text-lg font-medium tracking-[-0.01em]">{d.name}</h2>
          <p className="text-sm text-muted-foreground">{d.shared_role_name ? `Shared with ${d.shared_role_name}` : 'Only the owner sees this dashboard'}{d.mine ? '' : ', owned by someone else'}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => void qc.invalidateQueries({ queryKey: ['pinned-report-run'] })}><RefreshCw className="size-4" aria-hidden />Refresh all</Button>
          <Button variant="outline" size="sm" disabled={home.isPending} onClick={() => home.mutate(!d.is_home)}><Home className="size-4" aria-hidden />{d.is_home ? 'Remove from Home' : 'Set as my Home'}</Button>
          {d.mine && can('report.write') && <Button variant="outline" size="sm" onClick={() => setEditing(true)}><Pencil className="size-4" aria-hidden />Edit</Button>}
          {d.mine && can('report.write') && <Button variant="outline" size="sm" disabled={remove.isPending} onClick={() => setDeleting(true)}><Trash2 className="size-4" aria-hidden />Delete</Button>}
        </div>
      </div>
      {tiles.length === 0 ? (
        <EmptyState title="No tiles yet" hint="Ask Atlas a question and choose Add to dashboard, or edit this dashboard to pick saved reports." />
      ) : (
        <div className="grid grid-cols-1 gap-6 2xl:grid-cols-2">
          {tiles.map((t) => (
            <ReportTile key={t.report_id} id={t.report_id} name={t.name} definition={t.definition as Def} chartType={t.chart_type}
              actions={d.mine && can('report.write') ? <Button variant="ghost" size="icon-sm" aria-label={`Remove ${t.name} from this dashboard`} disabled={drop.isPending} onClick={() => drop.mutate(t.report_id)}><X className="size-4" aria-hidden /></Button> : undefined} />
          ))}
        </div>
      )}
      <EditDialog open={editing} onOpenChange={setEditing} current={q.data} />
      <AlertDialog open={deleting} onOpenChange={setDeleting}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete {d.name}?</AlertDialogTitle>
            <AlertDialogDescription>The dashboard disappears for everyone it is shared with. The reports on it stay.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep dashboard</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); remove.mutate() }} disabled={remove.isPending}>Delete dashboard</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

export default function Dashboards() {
  const { can } = useMe()
  const [params, setParams] = useSearchParams()
  const [creating, setCreating] = useState(false)
  const list = useQuery({ queryKey: ['dashboards'], queryFn: () => ok(api.GET('/dashboards')) })
  const selected = params.get('d') ?? list.data?.find((d) => d.is_home)?.id ?? list.data?.[0]?.id
  return (
    <div className="space-y-6">
      <PageHeader title="Dashboards" description="A dashboard is a set of report tiles. Build one from an Ask Atlas answer or from saved reports, share it with a role, and set one as your Home."
        actions={can('report.write') && <Button onClick={() => setCreating(true)}><Plus className="size-4" aria-hidden />New dashboard</Button>} />
      {list.error ? <ErrorState error={list.error} onRetry={() => void list.refetch()} /> : list.isPending ? <Skeleton className="h-40 w-full" /> : list.data.length === 0 ? (
        <EmptyState title="No dashboards yet" hint="Ask Atlas a question and choose Add to dashboard, or create one from your saved reports." action={can('report.write') ? <Button onClick={() => setCreating(true)}>New dashboard</Button> : undefined} />
      ) : (
        <div className="grid gap-6 lg:grid-cols-[16rem_minmax(0,1fr)]">
          <nav aria-label="Dashboards">
            <ul className="flex gap-2 overflow-x-auto pb-1 lg:flex-col lg:overflow-visible">
              {list.data.map((d: Dash) => (
                <li key={d.id} className="shrink-0 lg:shrink">
                  <button type="button" aria-current={d.id === selected ? 'true' : undefined} onClick={() => setParams({ d: d.id })}
                    className={cn('flex w-full min-w-40 flex-col items-start gap-1 rounded-card px-4 py-3 text-left text-sm outline-offset-2 transition-colors', d.id === selected ? 'bg-primary text-primary-foreground' : 'bg-card shadow-soft ring-1 ring-border/70 hover:bg-muted')}>
                    <span className="max-w-full truncate font-medium">{d.name}</span>
                    <span className="flex flex-wrap gap-1">
                      {d.is_home && <Badge variant="success">Home</Badge>}
                      {!d.mine && <Badge variant="info">Shared with you</Badge>}
                      <span className={cn('text-xs', d.id === selected ? 'text-primary-foreground/80' : 'text-muted-foreground')}>{d.tiles} {d.tiles === 1 ? 'tile' : 'tiles'}</span>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </nav>
          {selected && <Board key={selected} id={selected} />}
        </div>
      )}
      <EditDialog open={creating} onOpenChange={setCreating} />
    </div>
  )
}
