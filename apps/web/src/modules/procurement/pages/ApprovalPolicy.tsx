import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { Field } from '@/components/form'
import { ErrorState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'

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
  return <PolicyForm key={JSON.stringify(policy.data)} policy={policy.data} roles={roles.data ?? []} />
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

  return (
    <div className="space-y-6">
      <PageHeader title="Approval policy" description="Who must approve a purchase order, by its size. Steps run in order and each person decides at most one step of an order." />
      <p className="rounded-lg bg-muted px-4 py-3 text-sm">
        {policy.is_default ? 'No policy is set, so one approval by anyone who can approve, other than the order’s creator, is enough.'
          : 'Orders are approved in the steps below. An order in another currency than the policy’s needs every step.'}
      </p>
      <form className="max-w-3xl space-y-5" noValidate onSubmit={(e) => { e.preventDefault(); save.mutate(body) }}>
        <div className="max-w-60"><Field label="Currency" htmlFor="ap-currency" hint="Thresholds are in this currency">
          <Input id="ap-currency" value={currency} maxLength={3} onChange={(e) => setCurrency(e.target.value.toUpperCase())} /></Field></div>
        <ol aria-label="Approval steps" className="space-y-3">
          {rows.map((r, i) => (
            <li key={i} className="grid items-end gap-3 rounded-lg border bg-card p-4 sm:grid-cols-[4rem_minmax(0,1fr)_minmax(0,1.4fr)_auto]">
              <p className="pb-2 text-sm font-semibold">Step {i + 1}</p>
              <Field label={`Order total from (step ${i + 1})`} htmlFor={`ap-min-${i}`} hint={i === 0 ? 'The first step applies to every order' : undefined}>
                <Input id={`ap-min-${i}`} inputMode="decimal" value={r.min} readOnly={i === 0} onChange={(e) => set(i, { min: e.target.value })} />
              </Field>
              <Field label={`Approver for step ${i + 1}`}>
                <OptionSelect label={`Approver for step ${i + 1}`} className="w-full" value={r.role} onChange={(role) => set(i, { role })} options={roleOptions} />
              </Field>
              <Button type="button" variant="outline" size="icon" aria-label={`Remove step ${i + 1}`} disabled={i === 0 || i !== rows.length - 1} onClick={() => setRows(rows.slice(0, -1))}>
                <Trash2 className="size-4" aria-hidden />
              </Button>
            </li>
          ))}
        </ol>
        {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" disabled={rows.length >= 10} onClick={() => setRows([...rows, { min: '', role: ANYONE }])}><Plus className="size-4" aria-hidden />Add step</Button>
          <Button type="submit" disabled={save.isPending}>Save policy</Button>
          {!policy.is_default && <Button type="button" variant="ghost" disabled={save.isPending} onClick={() => save.mutate([])}>Restore default</Button>}
        </div>
      </form>
    </div>
  )
}
