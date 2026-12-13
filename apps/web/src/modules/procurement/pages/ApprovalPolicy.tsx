import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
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
    <form noValidate onSubmit={(e) => { e.preventDefault(); save.mutate(min.trim() || null) }} className="space-y-3 rounded-xl border bg-card p-4">
      <div>
        <h2 className="text-sm font-semibold">Requisition approval</h2>
        <p className="text-xs text-muted-foreground">
          {policy.min_amount ? `A requisition estimated at ${policy.min_amount} ${policy.currency} or more needs two different approvers, neither its creator.`
            : 'No threshold is set, so one approval is enough. Set one to require two approvers above an estimated amount.'}
        </p>
      </div>
      <div className="flex flex-wrap items-end gap-3">
        <label className="space-y-1 text-sm">Two approvals from (estimated amount)
          <Input id="rp-min" inputMode="decimal" value={min} className="w-40 tabular-nums" onChange={(e) => setMin(e.target.value)} />
        </label>
        <label className="space-y-1 text-sm">Currency
          <CurrencySelect id="rp-currency" label="Currency" className="w-56" value={currency} onChange={setCurrency} />
        </label>
        <Button type="submit" disabled={save.isPending}>Save requisition policy</Button>
        {policy.min_amount && <Button type="button" variant="ghost" disabled={save.isPending} onClick={() => save.mutate(null)}>Restore default</Button>}
      </div>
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
      <form noValidate onSubmit={(e) => { e.preventDefault(); save.mutate(body) }} className="overflow-hidden rounded-xl border bg-card">
        <div className="flex min-h-14 flex-wrap items-center justify-between gap-3 border-b px-4 py-2">
          <div>
            <h2 className="text-sm font-semibold">Approval steps ({rows.length})</h2>
            <p className="text-xs text-muted-foreground">The first step applies to every order. Thresholds are in the currency on the right.</p>
          </div>
          <div className="flex items-center gap-2">
            <label htmlFor="ap-currency" className="text-sm">Currency</label>
            <CurrencySelect id="ap-currency" label="Currency" className="w-56" value={currency} onChange={setCurrency} />
          </div>
        </div>
        <div aria-hidden className={cn('grid gap-3 border-b bg-muted/40 px-4 py-2 text-xs font-medium text-muted-foreground', columns)}>
          <span>Step</span><span>Order total from</span><span>Approver</span><span />
        </div>
        <ol aria-label="Approval steps" className="divide-y">
          {rows.map((r, i) => (
            <li key={i} className={cn('grid items-center gap-3 px-4 py-2.5', columns)}>
              <span className="text-sm font-semibold tabular-nums">{i + 1}</span>
              <Input aria-label={`Order total from (step ${i + 1})`} id={`ap-min-${i}`} inputMode="decimal" value={r.min} readOnly={i === 0} className={cn('tabular-nums', i === 0 && 'bg-muted/50')} onChange={(e) => set(i, { min: e.target.value })} />
              <OptionSelect label={`Approver for step ${i + 1}`} className="w-full" value={r.role} onChange={(role) => set(i, { role })} options={roleOptions} />
              <Button type="button" variant="ghost" size="icon" aria-label={`Remove step ${i + 1}`} disabled={i === 0 || i !== rows.length - 1} onClick={() => setRows(rows.slice(0, -1))}>
                <Trash2 className="size-4" aria-hidden />
              </Button>
            </li>
          ))}
        </ol>
        <WhyLocked className="border-t px-4 py-2">Step 1 starts at 0 because it applies to every order, so no order can be approved by nobody. The amounts of later steps must rise, which is why only the last step can be removed. If a workflow is active for purchase orders, it replaces this policy.</WhyLocked>
        {save.error && <MessageStrip tone="error" className="m-3">{save.error.message}</MessageStrip>}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t bg-muted/40 px-4 py-3">
          <Button type="button" variant="outline" disabled={rows.length >= 10} onClick={() => setRows([...rows, { min: '', role: ANYONE }])}><Plus className="size-4" aria-hidden />Add step</Button>
          <div className="flex gap-2">
            {!policy.is_default && <Button type="button" variant="ghost" disabled={save.isPending} onClick={() => save.mutate([])}>Restore default</Button>}
            <Button type="submit" disabled={save.isPending}>Save policy</Button>
          </div>
        </div>
      </form>
    </div>
  )
}
