import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Pin, PinOff, Play, Plus, Save, Trash2, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { useSearchParams } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, ErrorState, PageHeader, Section } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useMe } from '@/shell/me'
import { CHART_TYPES, type ChartType } from '../chart-data'
import { ReportView } from '../ReportView'
import { GuidePanel } from '@/components/guide'
import { reports as guide } from '@/help/reports'

type Def = components['schemas']['ReportRequest']
type Filter = components['schemas']['FilterSpec']
type Saved = components['schemas']['SavedReport']
type Dataset = components['schemas']['DatasetInfo']

const MAX_DIMS = 3
const MAX_MEASURES = 6
const OPS = { date: [['gte', 'on or after'], ['lte', 'on or before'], ['eq', 'on']], text: [['in', 'is any of']], uuid: [['eq', 'is']] } as const
const asChart = (s: string): ChartType => (['bar', 'line', 'donut'].includes(s) ? (s as ChartType) : 'table')

function Toggle({ id, label, checked, disabled, onChange }: { id: string; label: string; checked: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  return (
    <label htmlFor={id} className="flex items-center gap-2 text-sm">
      <Checkbox id={id} checked={checked} disabled={disabled} onCheckedChange={(v) => onChange(!!v)} />{label}
    </label>
  )
}

/** One filter line: the value control follows the filter's kind (a date, a list of allowed values, or free text). */
function FilterRow({ ds, f, onChange, onRemove }: { ds: Dataset; f: Filter; onChange: (f: Filter) => void; onRemove: () => void }) {
  const info = ds.filters.find((x) => x.key === f.key)
  const kind = (info?.kind ?? 'text') as keyof typeof OPS
  const pick = (key: string) => {
    const next = ds.filters.find((x) => x.key === key)!
    onChange({ key, op: next.kind === 'date' ? 'gte' : next.options.length ? 'in' : 'eq', values: [] })
  }
  return (
    <li className="flex flex-wrap items-center gap-2">
      <OptionSelect label="Filter field" value={f.key} onChange={pick} options={ds.filters.map((x) => ({ value: x.key, label: x.label }))} />
      {kind === 'date' ? (
        <>
          <OptionSelect label="Filter operator" value={f.op} onChange={(op) => onChange({ ...f, op })} options={OPS.date.map(([value, label]) => ({ value, label }))} />
          <Input aria-label="Date" type="date" className="w-40" value={f.values[0] ?? ''} onChange={(e) => onChange({ ...f, values: e.target.value ? [e.target.value] : [] })} />
        </>
      ) : info?.options.length ? (
        <fieldset className="flex flex-wrap gap-x-4 gap-y-1" aria-label={`${info.label} values`}>
          {info.options.map((o) => (
            <Toggle key={o} id={`f-${f.key}-${o}`} label={o.replaceAll('_', ' ')} checked={f.values.includes(o)}
              onChange={(on) => onChange({ ...f, op: 'in', values: on ? [...f.values, o] : f.values.filter((v) => v !== o) })} />
          ))}
        </fieldset>
      ) : (
        <Input aria-label={kind === 'uuid' ? 'Record id' : 'Value'} placeholder={kind === 'uuid' ? 'Record id' : 'Value'} className="w-72" value={f.values[0] ?? ''} onChange={(e) => onChange({ ...f, op: 'eq', values: e.target.value ? [e.target.value.trim()] : [] })} />
      )}
      <Button variant="ghost" size="icon" aria-label="Remove filter" onClick={onRemove}><X className="size-4" aria-hidden /></Button>
    </li>
  )
}

export default function Reports() {
  const { can } = useMe()
  const qc = useQueryClient()
  const catalogue = useQuery({ queryKey: ['report-datasets'], queryFn: () => ok(api.GET('/reports/datasets')), staleTime: 60_000 })
  const saved = useQuery({ queryKey: ['saved-reports'], queryFn: () => ok(api.GET('/saved-reports')) })
  const [dataset, setDataset] = useState('')
  const [dims, setDims] = useState<string[]>([])
  const [measures, setMeasures] = useState<string[]>([])
  const [filters, setFilters] = useState<Filter[]>([])
  const [sortKey, setSortKey] = useState('')
  const [desc, setDesc] = useState(true)
  const [chart, setChart] = useState<ChartType>('bar')
  const [open, setOpen] = useState<Saved | undefined>()
  const [saving, setSaving] = useState(false)
  const [name, setName] = useState('')
  const [shared, setShared] = useState(false)

  const datasets = catalogue.data?.datasets ?? []
  const ds = datasets.find((d) => d.key === dataset)
  const definition = (): Def => ({
    dataset, dimensions: dims, measures,
    filters: filters.filter((f) => f.values.length > 0),
    sort: sortKey ? [{ key: sortKey, desc }] : [],
  })
  const run = useMutation({ mutationFn: (body: Def) => ok(api.POST('/reports/run', { body })) })

  const load = (d: Def, c: ChartType, from?: Saved) => {
    setDataset(d.dataset); setDims(d.dimensions ?? []); setMeasures(d.measures); setFilters(d.filters ?? [])
    setSortKey(d.sort?.[0]?.key ?? ''); setDesc(d.sort?.[0]?.desc ?? false); setChart(c); setOpen(from)
    run.mutate(d)
  }
  const pickDataset = (key: string) => { setDataset(key); setDims([]); setMeasures([datasets.find((d) => d.key === key)?.measures[0]?.key ?? '']); setFilters([]); setSortKey(''); setOpen(undefined); run.reset() }
  const flip = (list: string[], set: (v: string[]) => void, key: string, on: boolean) => { set(on ? [...list, key] : list.filter((k) => k !== key)); if (!on && key === sortKey) setSortKey('') }

  // Search and links open a saved report as /reports?open=<id>; it loads once, then the address is cleaned.
  const [params, setParams] = useSearchParams()
  const wanted = params.get('open')
  useEffect(() => {
    if (!wanted || !saved.data || saved.isFetching) return // a stale cached list must not read as "not found"
    const r = saved.data.find((x) => x.id === wanted)
    // eslint-disable-next-line react-hooks/set-state-in-effect -- opening a saved report is synchronising the page with the address
    if (r) load(r.definition as Def, asChart(r.chart_type), r)
    else toast.error('That report was not found. It may have been deleted or not shared with you.')
    setParams({}, { replace: true })
    // eslint-disable-next-line react-hooks/exhaustive-deps -- load only when the id or the list arrives
  }, [wanted, saved.data, saved.isFetching])

  const refresh = () => qc.invalidateQueries({ queryKey: ['saved-reports'] })
  const save = useMutation({
    mutationFn: () => {
      const body = { name, definition: definition(), chart_type: chart, shared }
      return open?.mine && open.name === name ? ok(api.PUT('/saved-reports/{id}', { params: { path: { id: open.id } }, body })) : ok(api.POST('/saved-reports', { body }))
    },
    onSuccess: (r) => { toast.success('Report saved'); setSaving(false); setOpen(r); return refresh() },
  })
  const pin = useMutation({
    mutationFn: (r: Saved) => done(r.pinned ? api.DELETE('/saved-reports/{id}/pin', { params: { path: { id: r.id } } }) : api.PUT('/saved-reports/{id}/pin', { params: { path: { id: r.id } } })),
    onSuccess: (_, r) => { toast.success(r.pinned ? 'Removed from Home' : 'Pinned to Home'); void qc.invalidateQueries({ queryKey: ['pinned-reports'] }); return refresh() },
    onError: (e) => toast.error(e.message),
  })
  const remove = useMutation({
    mutationFn: (r: Saved) => done(api.DELETE('/saved-reports/{id}', { params: { path: { id: r.id } } })),
    onSuccess: (_, r) => { toast.success('Report deleted'); if (open?.id === r.id) setOpen(undefined); void qc.invalidateQueries({ queryKey: ['pinned-reports'] }); return refresh() },
    onError: (e) => toast.error(e.message),
  })

  const selectedKeys = [...dims, ...measures]
  const sortable = selectedKeys.map((k) => ({ value: k, label: ds?.dimensions.find((d) => d.key === k)?.label ?? ds?.measures.find((m) => m.key === k)?.label ?? k }))
  const writer = can('report.write')

  return (
    <div className="space-y-6">
      <PageHeader title="Reports" description="Pick a dataset, choose what to group by and what to total, then run it. Results respect your permissions; save a report to open it again, share it, or pin it to Home."
        actions={writer && ds && <Button variant="outline" onClick={() => { setName(open?.name ?? ''); setShared(open?.shared ?? false); setSaving(true) }}><Save className="size-4" aria-hidden />Save report</Button>} />
      <GuidePanel topic={guide} />

      {catalogue.error ? <ErrorState error={catalogue.error} onRetry={() => void catalogue.refetch()} /> : (
        <div className="grid grid-cols-1 gap-6 xl:grid-cols-2">
          <Section title="Saved reports">
            {saved.isPending ? <Skeleton className="h-16 w-full" /> : saved.error ? <ErrorState error={saved.error} onRetry={() => void saved.refetch()} /> : saved.data.length === 0 ? (
              <EmptyState title="No saved reports yet" hint="Run a report and choose Save report, or start from an example." className="py-6" />
            ) : (
              <ul className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70">
                {saved.data.map((r) => (
                  <li key={r.id} className="flex items-center gap-2 px-3 py-2 text-sm">
                    <button type="button" className="min-w-0 flex-1 text-left font-medium break-words hover:underline" onClick={() => load(r.definition as Def, asChart(r.chart_type), r)}>{r.name}</button>
                    {r.shared && <Badge variant="info">{r.mine ? 'Shared' : 'Shared with you'}</Badge>}
                    <Button variant="ghost" size="icon" aria-label={`${r.pinned ? 'Unpin' : 'Pin'} ${r.name} ${r.pinned ? 'from' : 'to'} Home`} onClick={() => pin.mutate(r)}>{r.pinned ? <PinOff className="size-4" aria-hidden /> : <Pin className="size-4" aria-hidden />}</Button>
                    {r.mine && writer && <Button variant="ghost" size="icon" aria-label={`Delete ${r.name}`} onClick={() => remove.mutate(r)}><Trash2 className="size-4" aria-hidden /></Button>}
                  </li>
                ))}
              </ul>
            )}
          </Section>
          <Section title="Examples" description="Ready-made reports over the datasets you may read. Open one, change it, then save your own copy.">
            <ul className="flex flex-wrap gap-2">
              {(catalogue.data?.examples ?? []).map((e) => (
                <li key={e.name}><Button variant="outline" size="sm" onClick={() => load(e.definition, asChart(e.chart_type))}>{e.name}</Button></li>
              ))}
              {catalogue.data && catalogue.data.examples.length === 0 && <li className="text-sm text-muted-foreground">No datasets are open to you yet.</li>}
            </ul>
          </Section>
        </div>
      )}

      <Section title="Report builder">
        <div className="space-y-5 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
          {catalogue.isPending ? <Skeleton className="h-24 w-full" /> : datasets.length === 0 ? (
            <EmptyState title="No datasets available" hint="Ask an administrator for read access to a module, such as purchasing or finance." className="border-0" />
          ) : (
            <>
              <div className="flex flex-wrap items-end gap-4">
                <Field label="Dataset" hint={ds?.description}>
                  <OptionSelect label="Dataset" value={dataset} onChange={pickDataset} options={[{ value: '', label: 'Choose a dataset' }, ...datasets.map((d) => ({ value: d.key, label: d.label }))]} className="w-64" />
                </Field>
              </div>
              {ds && (
                <>
                  <div className="grid gap-5 md:grid-cols-2">
                    <fieldset className="space-y-2">
                      <legend className="text-sm font-medium">Group by <span className="font-normal text-muted-foreground">(up to {MAX_DIMS})</span></legend>
                      <div className="grid gap-1.5 sm:grid-cols-2">
                        {ds.dimensions.map((d) => <Toggle key={d.key} id={`dim-${d.key}`} label={d.label} checked={dims.includes(d.key)} disabled={!dims.includes(d.key) && dims.length >= MAX_DIMS} onChange={(on) => flip(dims, setDims, d.key, on)} />)}
                      </div>
                    </fieldset>
                    <fieldset className="space-y-2">
                      <legend className="text-sm font-medium">Totals <span className="font-normal text-muted-foreground">(at least one)</span></legend>
                      <div className="grid gap-1.5 sm:grid-cols-2">
                        {ds.measures.map((m) => <Toggle key={m.key} id={`mea-${m.key}`} label={m.label} checked={measures.includes(m.key)} disabled={!measures.includes(m.key) && measures.length >= MAX_MEASURES} onChange={(on) => flip(measures, setMeasures, m.key, on)} />)}
                      </div>
                    </fieldset>
                  </div>
                  <div className="space-y-2">
                    <div className="flex items-center justify-between"><h3 className="text-sm font-medium">Filters</h3>
                      <Button variant="outline" size="sm" onClick={() => setFilters([...filters, { key: ds.filters[0].key, op: ds.filters[0].kind === 'date' ? 'gte' : ds.filters[0].options.length ? 'in' : 'eq', values: [] }])}><Plus className="size-4" aria-hidden />Add filter</Button></div>
                    {filters.length === 0 ? <p className="text-sm text-muted-foreground">No filters: every row of the dataset counts.</p> : (
                      <ul className="space-y-2">{filters.map((f, i) => <FilterRow key={i} ds={ds} f={f} onChange={(n) => setFilters(filters.map((x, j) => (j === i ? n : x)))} onRemove={() => setFilters(filters.filter((_, j) => j !== i))} />)}</ul>
                    )}
                  </div>
                  <div className="flex flex-wrap items-end gap-4">
                    <Field label="Sort by"><OptionSelect label="Sort by" value={sortKey} onChange={setSortKey} options={[{ value: '', label: 'Largest first' }, ...sortable]} className="w-52" /></Field>
                    <Field label="Direction"><OptionSelect label="Direction" value={desc ? 'desc' : 'asc'} onChange={(v) => setDesc(v === 'desc')} options={[{ value: 'desc', label: 'High to low' }, { value: 'asc', label: 'Low to high' }]} /></Field>
                    <Field label="Show as"><OptionSelect label="Show as" value={chart} onChange={(v) => setChart(asChart(v))} options={CHART_TYPES} /></Field>
                    <Button disabled={measures.length === 0 || run.isPending} onClick={() => run.mutate(definition())}><Play className="size-4" aria-hidden />Run report</Button>
                  </div>
                </>
              )}
            </>
          )}
        </div>
      </Section>

      {run.isIdle ? null : run.error ? <ErrorState error={run.error} onRetry={() => run.mutate(definition())} /> : (
        <Section title={open?.name ?? 'Result'}>
          <ReportView result={run.data} chart={chart} loading={run.isPending} />
        </Section>
      )}

      <FormDialog title="Save report" description="Reports you share are visible to everyone in your organisation, but each person still needs permission to read the data." open={saving} onOpenChange={setSaving}
        onSubmit={() => save.mutate()} pending={save.isPending} error={save.error} submitLabel={open?.mine && open.name === name ? 'Save changes' : 'Save'}>
        <Field label="Name" htmlFor="sr-name"><Input id="sr-name" required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} /></Field>
        <Toggle id="sr-shared" label="Share with everyone in my organisation" checked={shared} onChange={setShared} />
      </FormDialog>
    </div>
  )
}
