import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { ErrorState, MessageStrip, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'
import { CurrencySelect } from '@/components/currency-select'
import { WhyLocked, GuidePanel } from '@/components/guide'
import { approvalPolicy as guide } from '@/help/finance'

type Row = { min: string; role: string }
type Policy = components['schemas']['PolicyView']
const ANYONE = '__any'

const rowsOf = (p: Policy): Row[] => (p.is_default ? [{ min: '0', role: ANYONE }] : p.steps.map((s) => ({ min: s.min_amount, role: s.role_id ?? ANYONE })))

/** The approval policy for purchase orders: who decides, at which order size. Saved as a whole; the server validates it. */
export default function ApprovalPolicy() {
  const policy = useQuery({ queryKey: ['approval-policy'], queryFn: () => ok(api.GET('/approval-policy')) })
  const roles = useQuery({ queryKey: ['roles'], queryFn: () => ok(api.GET('/roles')) })
  if (policy.isPending) return <div role="status" aria-label="Loading policy"><Skeleton className="h-40 w-full" /></div>
  if (policy.error) return <ErrorState error={policy.error} onRetry={() => policy.refetch()} />
  // Keyed on the saved policy, so the form starts again from it after every save without an effect copying state.
  return (
    <div className="space-y-8">
      <PolicyForm key={JSON.stringify(policy.data)} policy={policy.data} roles={roles.data ?? []} />
      <RequisitionPolicy />
    </div>
  )
}

/** Requisitions: from this estimated amount a second, different approver is needed (ADR 0027). */
function RequisitionPolicy() {
  const policy = useQuery({ queryKey: ['requisition-approval-policy'], queryFn: () => ok(api.GET('/requisition-approval-policy')) })
  if (policy.isPending) return <Skeleton className="h-24 w-full" />
  if (policy.error) return <ErrorState error={policy.error} onRetry={() => policy.refetch()} />
  return <RequisitionPolicyForm key={JSON.stringify(policy.data)} policy={policy.data} />
}

function RequisitionPolicyForm({ policy }: { policy: components['schemas']['RequisitionPolicy'] }) {
  const qc = useQueryClient()
  const [currency, setCurrency] = useState(policy.currency ?? 'INR')
  const [min, setMin] = useState(policy.min_amount ?? '')
  const save = useMutation({
    mutationFn: (min_amount: string | null) => ok(api.PUT('/requisition-approval-policy', { body: { currency, min_amount } })),
    onSuccess: (_, m) => { toast.success(m ? 'Requisition policy saved' : 'Default restored'); return qc.invalidateQueries({ queryKey: ['requisition-approval-policy'] }) },
  })
  return (
    <form noValidate onSubmit={(e) => { e.preventDefault(); save.mutate(min.trim() || null) }} className="space-y-4 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70 sm:p-6">
      <div>
        <h2 className="text-base font-semibold tracking-tight">Requisition approval</h2>
        <p className="text-sm text-muted-foreground">
          {policy.min_amount ? `A requisition estimated at ${policy.min_amount} ${policy.currency} or more needs two different approvers, neither its creator.`
            : 'No threshold is set, so one approval is enough. Set one to require two approvers above an estimated amount.'}
        </p>
      </div>
      <FilterBar label="Requisition policy" className="bg-transparent p-0 shadow-none ring-0 sm:p-0"
        actions={<>
          <Button type="submit" disabled={save.isPending}>Save requisition policy</Button>
          {policy.min_amount && <Button type="button" variant="secondary" disabled={save.isPending} onClick={() => save.mutate(null)}>Restore default</Button>}
        </>}>
        <FilterField label="Two approvals from (estimated amount)" width="w-80"><Input inputMode="decimal" value={min} className="tabular-nums" onChange={(e) => setMin(e.target.value)} /></FilterField>
        <FilterField label="Currency" width="w-72"><CurrencySelect label="Currency" value={currency} onChange={setCurrency} /></FilterField>
      </FilterBar>
      {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
    </form>
  )
}

function PolicyForm({ policy, roles }: { policy: Policy; roles: components['schemas']['RoleRow'][] }) {
  const qc = useQueryClient()
  const [currency, setCurrency] = useState(policy.currency ?? 'INR')
  const [rows, setRows] = useState<Row[]>(rowsOf(policy))
  const roleOptions = [{ value: ANYONE, label: 'Anyone who can approve' },
    ...roles.filter((r) => r.permissions.includes('purchase_order.approve')).map((r) => ({ value: r.id, label: r.name.charAt(0).toUpperCase() + r.name.slice(1) }))]
  const save = useMutation({
    mutationFn: (steps: { min_amount: string; role_id: string | null }[]) => done(api.PUT('/approval-policy', { body: { currency, steps } })),
    onSuccess: (_, steps) => { toast.success(steps.length ? 'Approval policy saved' : 'Default policy restored'); return qc.invalidateQueries({ queryKey: ['approval-policy'] }) },
  })
  const set = (i: number, patch: Partial<Row>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)))
  const body = rows.map((r) => ({ min_amount: r.min.trim() || '0', role_id: r.role === ANYONE ? null : r.role }))

  const columns = 'grid-cols-[3.5rem_minmax(0,1fr)_minmax(0,1.4fr)_2.5rem]'
  return (
    <div className="space-y-5">
      <PageHeader title="Approval policy" description="Who must approve a purchase order, by its size. Steps run in order and each person decides at most one step of an order." />
      <GuidePanel topic={guide} onUseExample={() => { setCurrency('EUR'); setRows([{ min: '0', role: ANYONE }, { min: '5000', role: roles.find((r) => r.name === 'admin' && r.permissions.includes('purchase_order.approve'))?.id ?? ANYONE }]) }} />
      <MessageStrip tone={policy.is_default ? 'info' : 'success'}>
        {policy.is_default ? 'No policy is set, so one approval by anyone who can approve, other than the order’s creator, is enough.'
          : 'Orders are approved in the steps below. An order in another currency than the policy’s needs every step.'}
      </MessageStrip>
      <form noValidate onSubmit={(e) => { e.preventDefault(); save.mutate(body) }} className="overflow-hidden rounded-card bg-card shadow-soft ring-1 ring-border/70">
        <div className="flex flex-wrap items-start justify-between gap-4 px-5 pt-5 pb-3 sm:px-6">
          <div>
            <h2 className="text-base font-semibold tracking-tight">Approval steps ({rows.length})</h2>
            <p className="text-sm text-muted-foreground">The first step applies to every order. Thresholds are in the currency on the right.</p>
          </div>
          <FilterField label="Currency" width="w-72"><CurrencySelect label="Currency" value={currency} onChange={setCurrency} /></FilterField>
        </div>
        <div aria-hidden className={cn('mx-5 grid h-(--control-sm) items-center gap-3 rounded-pill bg-grid-head px-4 text-[0.8125rem] font-semibold text-muted-foreground sm:mx-6', columns)}>
          <span>Step</span><span>Order total from</span><span>Approver</span><span />
        </div>
        <ol aria-label="Approval steps" className="divide-y px-1 sm:px-2">
          {rows.map((r, i) => (
            <li key={i} className={cn('grid items-center gap-3 px-4 py-3', columns)}>
              <span className="text-sm font-semibold tabular-nums">{i + 1}</span>
              <Input aria-label={`Order total from (step ${i + 1})`} id={`ap-min-${i}`} inputMode="decimal" value={r.min} readOnly={i === 0} className={cn('tabular-nums', i === 0 && 'bg-muted')} onChange={(e) => set(i, { min: e.target.value })} />
              <OptionSelect label={`Approver for step ${i + 1}`} className="w-full" value={r.role} onChange={(role) => set(i, { role })} options={roleOptions} />
              <Button type="button" variant="ghost" size="icon" aria-label={`Remove step ${i + 1}`} disabled={i === 0 || i !== rows.length - 1} onClick={() => setRows(rows.slice(0, -1))}>
                <Trash2 className="size-4" aria-hidden />
              </Button>
            </li>
          ))}
        </ol>
        <WhyLocked className="px-5 pb-3 sm:px-6">Step 1 starts at 0 because it applies to every order, so no order can be approved by nobody. The amounts of later steps must rise, which is why only the last step can be removed. If a workflow is active for purchase orders, it replaces this policy.</WhyLocked>
        {save.error && <MessageStrip tone="error" className="m-3">{save.error.message}</MessageStrip>}
        <div className="flex flex-wrap items-center justify-between gap-2 px-5 pt-1 pb-5 sm:px-6">
          <Button type="button" variant="outline" disabled={rows.length >= 10} onClick={() => setRows([...rows, { min: '', role: ANYONE }])}><Plus className="size-4" aria-hidden />Add step</Button>
          <div className="flex gap-2">
            {!policy.is_default && <Button type="button" variant="secondary" disabled={save.isPending} onClick={() => save.mutate([])}>Restore default</Button>}
            <Button type="submit" disabled={save.isPending}>Save policy</Button>
          </div>
        </div>
      </form>
    </div>
  )
}
