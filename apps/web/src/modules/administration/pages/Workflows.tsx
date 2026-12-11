import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ArrowDown, ArrowUp, Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { ErrorState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { formatDateTime } from '@/lib/format'
import { cn } from '@/lib/utils'
import { useMe } from '@/shell/me'

type Definition = components['schemas']['DefinitionView']
type Role = components['schemas']['RoleRow']
type Step = components['schemas']['StepView']
type Input = components['schemas']['WorkflowStepInput']
type Row = { name: string; min: string; currency: string; company: string; warehouse: string; kind: 'role' | 'user'; role: string; user: string; mode: 'any' | 'all' }

const NONE = '__none'
/** The document types, the permission an approver needs, and whether the server calls the engine for them yet. */
const TYPES = [
  { id: 'purchase_order', label: 'Purchase order', perm: 'purchase_order.approve', wired: true },
  { id: 'requisition', label: 'Requisition', perm: 'requisition.approve', wired: true },
  { id: 'supplier_invoice', label: 'Supplier invoice', perm: 'supplier_invoice.post', wired: true },
  { id: 'sales_order', label: 'Sales order', perm: 'sales_order.confirm', wired: false },
  { id: 'customer_invoice', label: 'Customer invoice', perm: 'customer_invoice.post', wired: false },
  { id: 'journal_entry', label: 'Journal entry', perm: 'journal.post', wired: false },
]
const blankRow = (): Row => ({ name: '', min: '', currency: 'INR', company: NONE, warehouse: NONE, kind: 'role', role: NONE, user: NONE, mode: 'any' })
const rowOf = (s: Step): Row => ({
  name: s.name, min: s.min_amount ?? '', currency: s.currency ?? 'INR', company: s.company_id ?? NONE, warehouse: s.warehouse_id ?? NONE,
  kind: s.approver_kind === 'user' ? 'user' : 'role', role: s.role_id ?? NONE, user: s.user_id ?? NONE, mode: s.mode === 'all' ? 'all' : 'any',
})
const inputOf = (r: Row, first: boolean): Input => ({
  name: r.name.trim() || null,
  min_amount: !first && r.min.trim() ? r.min.trim() : null,
  currency: !first && r.min.trim() ? r.currency.trim().toUpperCase() : null,
  company_id: !first && r.company !== NONE ? r.company : null,
  warehouse_id: !first && r.warehouse !== NONE ? r.warehouse : null,
  approver_kind: r.kind,
  role_id: r.kind === 'role' && r.role !== NONE ? r.role : null,
  user_id: r.kind === 'user' && r.user !== NONE ? r.user : null,
  mode: r.kind === 'role' ? r.mode : 'any',
})
const title = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Approval workflows per document type: versioned steps with conditions and approvers, enforced by the server (ADR 0042). */
export default function Workflows() {
  const [type, setType] = useState(TYPES[0].id)
  const all = useQuery({ queryKey: ['workflows'], queryFn: () => ok(api.GET('/workflows')) })
  if (all.isPending) return <div role="status" aria-label="Loading workflows"><Skeleton className="h-48 w-full" /></div>
  if (all.error) return <ErrorState error={all.error} onRetry={() => all.refetch()} />
  const versions = all.data.filter((d) => d.doc_type === type)
  return (
    <div className="space-y-6">
      <PageHeader title="Workflows" description="Who must approve each kind of document, by its size and place. A document type with no active workflow keeps its built-in approval rules. The creator never approves their own document." />
      <nav aria-label="Document types" className="flex flex-wrap gap-2">
        {TYPES.map((t) => {
          const active = all.data.find((d) => d.doc_type === t.id && d.status === 'active')
          return (
            <Button key={t.id} variant={t.id === type ? 'default' : 'outline'} aria-pressed={t.id === type} onClick={() => setType(t.id)}>
              {t.label}<span className="ml-2 text-xs opacity-80">{active ? `v${active.version}` : 'off'}</span>
            </Button>
          )
        })}
      </nav>
      <TypeEditor key={`${type}:${versions.find((v) => v.status === 'active')?.id ?? 'none'}`} type={TYPES.find((t) => t.id === type)!} versions={versions} />
    </div>
  )
}

function TypeEditor({ type, versions }: { type: (typeof TYPES)[number]; versions: Definition[] }) {
  const qc = useQueryClient()
  const { can } = useMe()
  const write = can('workflow.write')
  const active = versions.find((v) => v.status === 'active')
  const [rows, setRows] = useState<Row[]>(active ? active.steps.map(rowOf) : [blankRow()])
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')) })
  const users = useQuery({ queryKey: ['users', 'all-for-workflow'], queryFn: () => ok(api.GET('/users', { params: { query: { limit: 200, active: true } } })) })
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const warehouses = useQuery({ queryKey: ['warehouses'], queryFn: () => ok(api.GET('/warehouses')) })
  const refresh = () => qc.invalidateQueries({ queryKey: ['workflows'] })
  const publish = useMutation({
    mutationFn: () => ok(api.PUT('/workflows/{doc_type}', { params: { path: { doc_type: type.id } }, body: { steps: rows.map((r, i) => inputOf(r, i === 0)) } })),
    onSuccess: (d) => { toast.success(`Version ${d.version} is active`); return refresh() },
  })
  const off = useMutation({
    mutationFn: () => done(api.DELETE('/workflows/{doc_type}/active', { params: { path: { doc_type: type.id } } })),
    onSuccess: () => { toast.success('Workflow switched off'); return refresh() },
  })
  const set = (i: number, patch: Partial<Row>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)))
  const move = (i: number, d: number) => { const j = i + d; if (j < 0 || j >= rows.length) return; const n = [...rows];[n[i], n[j]] = [n[j], n[i]]; setRows(n) }
  const roleOptions = [{ value: NONE, label: 'Choose a role' }, ...(roles.data ?? []).filter((r: Role) => r.permissions.includes(type.perm)).map((r: Role) => ({ value: r.id, label: title(r.name) }))]
  const userOptions = [{ value: NONE, label: 'Choose a person' }, ...(users.data?.items ?? []).map((u) => ({ value: u.id, label: u.display_name ?? u.email ?? u.id }))]
  const companyOptions = [{ value: NONE, label: 'Any company' }, ...(companies.data ?? []).map((c) => ({ value: c.id, label: c.name }))]
  const warehouseOptions = [{ value: NONE, label: 'Any warehouse' }, ...(warehouses.data ?? []).map((w) => ({ value: w.id, label: w.code }))]
  const next = (versions[0]?.version ?? 0) + 1

  return (
    <div className="space-y-6">
      {!type.wired && <MessageStrip tone="warning">Workflows for this document type can be defined and tried out, but its approve or post action does not enforce them yet.</MessageStrip>}
      <MessageStrip tone={active ? 'success' : 'info'}>
        {active ? `Version ${active.version} is active since ${formatDateTime(active.created_at)}. Documents already in approval finish under the version they started with.`
          : `No workflow is active for ${type.label.toLowerCase()}s: the built-in approval rules apply.`}
      </MessageStrip>
      <form noValidate onSubmit={(e) => { e.preventDefault(); publish.mutate() }} className="overflow-hidden rounded-xl border bg-card">
        <div className="border-b px-4 py-3">
          <h2 className="text-sm font-semibold">Steps ({rows.length})</h2>
          <p className="text-xs text-muted-foreground">Steps run in order. A step with a condition is skipped for documents that do not meet it. Step 1 applies to every document.</p>
        </div>
        <ol aria-label="Workflow steps" className="divide-y">
          {rows.map((r, i) => {
            const n = i + 1
            return (
              <li key={i} className="space-y-3 px-4 py-3">
                <div className="flex flex-wrap items-center gap-3">
                  <span className="w-14 text-sm font-semibold tabular-nums">Step {n}</span>
                  <Input aria-label={`Step ${n} name`} placeholder="Name (optional)" value={r.name} maxLength={80} className="w-56" onChange={(e) => set(i, { name: e.target.value })} />
                  <div className="ml-auto flex gap-1">
                    <Button type="button" variant="ghost" size="icon" aria-label={`Move step ${n} up`} disabled={i === 0} onClick={() => move(i, -1)}><ArrowUp className="size-4" aria-hidden /></Button>
                    <Button type="button" variant="ghost" size="icon" aria-label={`Move step ${n} down`} disabled={i === rows.length - 1} onClick={() => move(i, 1)}><ArrowDown className="size-4" aria-hidden /></Button>
                    <Button type="button" variant="ghost" size="icon" aria-label={`Remove step ${n}`} disabled={rows.length === 1} onClick={() => setRows(rows.filter((_, j) => j !== i))}><Trash2 className="size-4" aria-hidden /></Button>
                  </div>
                </div>
                <div className="flex flex-wrap items-end gap-3">
                  {/* Whichever step is first has no condition, so moving steps keeps that rule visible. */}
                  <label className="space-y-1 text-xs text-muted-foreground">Amount from
                    <Input aria-label={`Step ${n} amount from`} inputMode="decimal" disabled={i === 0} value={i === 0 ? '' : r.min} placeholder={i === 0 ? 'Always' : 'No minimum'} className="w-32 tabular-nums" onChange={(e) => set(i, { min: e.target.value })} />
                  </label>
                  <label className="space-y-1 text-xs text-muted-foreground">Currency
                    <Input aria-label={`Step ${n} currency`} disabled={i === 0} value={r.currency} maxLength={3} className="w-20 uppercase" onChange={(e) => set(i, { currency: e.target.value.toUpperCase() })} />
                  </label>
                  <OptionSelect label={`Step ${n} company`} className="w-44" value={i === 0 ? NONE : r.company} onChange={(company) => set(i, { company })} options={companyOptions} />
                  <OptionSelect label={`Step ${n} warehouse`} className="w-40" value={i === 0 ? NONE : r.warehouse} onChange={(warehouse) => set(i, { warehouse })} options={warehouseOptions} />
                </div>
                <div className="flex flex-wrap items-end gap-3">
                  <OptionSelect label={`Step ${n} approver type`} className="w-36" value={r.kind} onChange={(kind) => set(i, { kind: kind as Row['kind'] })} options={[{ value: 'role', label: 'A role' }, { value: 'user', label: 'One person' }]} />
                  {r.kind === 'role'
                    ? <OptionSelect label={`Step ${n} role`} className="w-48" value={r.role} onChange={(role) => set(i, { role })} options={roleOptions} />
                    : <OptionSelect label={`Step ${n} person`} className="w-56" value={r.user} onChange={(user) => set(i, { user })} options={userOptions} />}
                  {r.kind === 'role' && <OptionSelect label={`Step ${n} mode`} className="w-52" value={r.mode} onChange={(mode) => set(i, { mode: mode as Row['mode'] })} options={[{ value: 'any', label: 'Any one holder' }, { value: 'all', label: 'Every holder' }]} />}
                </div>
              </li>
            )
          })}
        </ol>
        {publish.error && <MessageStrip tone="error" className="m-3">{publish.error.message}</MessageStrip>}
        {off.error && <MessageStrip tone="error" className="m-3">{off.error.message}</MessageStrip>}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t bg-muted/40 px-4 py-3">
          <Button type="button" variant="outline" disabled={!write || rows.length >= 10} onClick={() => setRows([...rows, blankRow()])}><Plus className="size-4" aria-hidden />Add step</Button>
          <div className="flex gap-2">
            {active && <Button type="button" variant="ghost" disabled={!write || off.isPending} onClick={() => off.mutate()}>Switch off</Button>}
            <Button type="submit" disabled={!write || publish.isPending}>{`Activate as version ${next}`}</Button>
          </div>
        </div>
      </form>
      <Explainer type={type} active={!!active} />
      {versions.length > 0 && (
        <Section title="Versions" description="A new version replaces the active one for new documents; running ones keep theirs.">
          <ul className="divide-y text-sm">
            {versions.map((v) => (
              <li key={v.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                <span><span className="font-medium">Version {v.version}</span> <span className="text-muted-foreground">{v.status}, {v.steps.length} {v.steps.length === 1 ? 'step' : 'steps'}, {formatDateTime(v.created_at)}</span></span>
                <Button type="button" variant="ghost" size="sm" aria-label={`Load version ${v.version} into the editor`} onClick={() => setRows(v.steps.map(rowOf))}>Load into editor</Button>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </div>
  )
}

/** Dry run: asks the server which steps and approvers a document of a given size would meet. */
function Explainer({ type, active }: { type: (typeof TYPES)[number]; active: boolean }) {
  const [amount, setAmount] = useState('')
  const [currency, setCurrency] = useState('INR')
  const run = useMutation({
    mutationFn: () => ok(api.POST('/workflows/{doc_type}/explain', { params: { path: { doc_type: type.id } }, body: { amount: amount.trim() || null, currency: currency.trim() || null } })),
  })
  const r = run.data
  return (
    <Section title="Who would approve?" description={`Try an amount against the active ${type.label.toLowerCase()} workflow.`}>
      <form noValidate onSubmit={(e) => { e.preventDefault(); run.mutate() }} className="flex flex-wrap items-end gap-3">
        <label className="space-y-1 text-sm">Amount
          <Input id="wf-amount" inputMode="decimal" value={amount} className="w-40 tabular-nums" onChange={(e) => setAmount(e.target.value)} />
        </label>
        <label className="space-y-1 text-sm">Currency
          <Input id="wf-currency" value={currency} maxLength={3} className="w-20 uppercase" onChange={(e) => setCurrency(e.target.value.toUpperCase())} />
        </label>
        <Button type="submit" variant="outline" disabled={!active || run.isPending}>Explain</Button>
      </form>
      {!active && <p className="mt-2 text-sm text-muted-foreground">Activate a version to try it.</p>}
      {run.error && <MessageStrip tone="error" className="mt-3">{run.error.message}</MessageStrip>}
      {r && r.active && (
        <ol aria-label="Explanation" className="mt-3 divide-y text-sm">
          {r.steps.map((s) => (
            <li key={s.step.step_no} className={cn('flex flex-wrap items-center justify-between gap-2 py-2', !s.applies && 'text-muted-foreground')}>
              <span><span className="font-medium">Step {s.step.step_no}</span>{s.step.name && ` ${s.step.name}`}: {s.step.approver_kind === 'user' ? s.step.user_name ?? 'one person' : `${s.step.mode === 'all' ? 'every holder of' : 'any holder of'} ${title(s.step.role_name ?? 'a role')}`}</span>
              <span>{s.applies ? `needed, ${s.eligible} possible ${s.eligible === 1 ? 'approver' : 'approvers'}` : 'not needed'}</span>
            </li>
          ))}
        </ol>
      )}
    </Section>
  )
}
