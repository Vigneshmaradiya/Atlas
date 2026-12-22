import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { useBaseCurrency } from '@/lib/currencies'

const NONE = 'none'
// goods_issue_production is accepted by the server but no flow uses it yet (ADR 0018), so it is not offered.
const KINDS = [
  { kind: 'goods_receipt', label: 'Goods receipt', debit: 'Inventory', credit: 'Goods received not invoiced (GRNI)', hint: 'Posted when goods are received; the supplier invoice later clears GRNI.' },
  { kind: 'goods_issue_sale', label: 'Delivery to a customer', debit: 'Cost of goods sold', credit: 'Inventory', hint: 'At the average cost of the stock that left.' },
  { kind: 'production_receipt', label: 'Production completion', debit: 'Finished goods inventory', credit: 'Component inventory', hint: 'Work in progress is not modelled: components move straight to the finished product.' },
  { kind: 'stock_adjustment', label: 'Stock count variance', debit: 'Inventory (gain)', credit: 'Adjustment account', hint: 'A loss swaps the sides.' },
] as const

type Pair = { debit: string; credit: string }

/** Which accounts stock movements post to (ADR 0018). A kind left unset posts nothing, so existing flows keep working. */
export function PostingRules({ companyId }: { companyId: string }) {
  const qc = useQueryClient()
  const me = useMe()
  const canWrite = me.can('posting_rule.write')
  const [edits, setEdits] = useState<Record<string, Pair>>({})
  const base = useBaseCurrency(companyId)

  const accounts = useQuery({
    queryKey: ['accounts', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })),
  })
  const rules = useQuery({
    queryKey: ['posting-rules', companyId], enabled: !!companyId && me.can('posting_rule.read'),
    queryFn: () => ok(api.GET('/posting-rules', { params: { query: { company_id: companyId } } })),
  })
  const saved = (kind: string): Pair => {
    const r = rules.data?.find((x) => x.event_kind === kind)
    return { debit: r?.debit_account_id ?? NONE, credit: r?.credit_account_id ?? NONE }
  }
  const pair = (kind: string): Pair => edits[kind] ?? saved(kind)
  const ccy = base ?? rules.data?.[0]?.currency ?? 'EUR'
  const options = [{ value: NONE, label: 'Not set' }, ...(accounts.data ?? []).filter((a) => a.postable && a.active && !a.requires_cost_centre).map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))]

  const suggest = useMutation({
    mutationFn: () => ok(api.GET('/posting-rules/defaults', { params: { query: { company_id: companyId } } })),
    onSuccess: (d) => {
      setEdits(Object.fromEntries(d.rules.map((r) => [r.event_kind, { debit: r.debit_account_id ?? NONE, credit: r.credit_account_id ?? NONE }])))
    },
  })
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/posting-rules', { body: {
      company_id: companyId,
      currency: ccy,
      // A kind is on only when both of its accounts are chosen.
      rules: KINDS.filter((k) => pair(k.kind).debit !== NONE && pair(k.kind).credit !== NONE)
        .map((k) => ({ event_kind: k.kind, debit_account_id: pair(k.kind).debit, credit_account_id: pair(k.kind).credit })),
    } })),
    onSuccess: async () => {
      toast.success('Posting rules saved')
      setEdits({})
      await qc.invalidateQueries({ queryKey: ['posting-rules'] })
    },
  })

  return (
    <section aria-labelledby="fs-posting" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-1">
          <h2 id="fs-posting" className="text-base font-semibold">Stock posting rules</h2>
          <p className="max-w-2xl text-sm text-muted-foreground">Choose accounts to post stock movements to the ledger, at moving-average cost, in the same step as the movement. Leave a row on Not set to post nothing for it. Posting needs an open fiscal period covering today.</p>
          <p className="max-w-2xl text-xs text-muted-foreground"><span className="font-medium">Why are some accounts missing, and why did a row not save?</span> Only active accounts you can post to are listed, and accounts that require a cost centre are left out. A row is saved only when both its debit and credit account are chosen; a row with just one side is dropped, not saved half-way.</p>
        </div>
        <Button type="button" variant="outline" disabled={!canWrite || suggest.isPending || !companyId} onClick={() => suggest.mutate()}>Suggest from starter chart</Button>
      </div>
      <div className="space-y-4">
        {KINDS.map((k) => (
          <div key={k.kind} className="grid gap-3 border-b pb-4 last:border-0 last:pb-0 sm:grid-cols-2">
            <div className="space-y-1.5">
              <Label>{k.label}: debit ({k.debit})</Label>
              <OptionSelect label={`${k.label} debit account`} className="w-full" value={pair(k.kind).debit} options={options}
                onChange={(v) => setEdits({ ...edits, [k.kind]: { ...pair(k.kind), debit: v } })} />
            </div>
            <div className="space-y-1.5">
              <Label>{k.label}: credit ({k.credit})</Label>
              <OptionSelect label={`${k.label} credit account`} className="w-full" value={pair(k.kind).credit} options={options}
                onChange={(v) => setEdits({ ...edits, [k.kind]: { ...pair(k.kind), credit: v } })} />
            </div>
            <p className="text-xs text-muted-foreground sm:col-span-2">{k.hint}</p>
          </div>
        ))}
      </div>
      <div className="max-w-xs space-y-1.5">
        <Label>Ledger currency</Label>
        <p className="text-sm font-medium" data-testid="ledger-currency">{ccy}</p>
        <p className="text-xs text-muted-foreground">Stock entries are always posted in the company's base currency. Change it under Administration &gt; Currencies.</p>
      </div>
      {(save.error || suggest.error) && <p role="alert" className="text-sm text-destructive">{(save.error ?? suggest.error)?.message}</p>}
      <div className="flex justify-end">
        <Button type="button" disabled={!canWrite || save.isPending || !companyId} onClick={() => save.mutate()}>Save posting rules</Button>
      </div>
    </section>
  )
}
