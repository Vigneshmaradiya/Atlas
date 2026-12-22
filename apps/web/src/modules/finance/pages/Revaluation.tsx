import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DateField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { EmptyState, PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { GuidePanel } from '@/components/guide'
import { revaluation as guide } from '@/help/finance'
import { formatMoney, formatRate } from '@/lib/format'
import { useMe } from '@/shell/me'
import { useCompany } from '../CompanyPicker'

type Line = components['schemas']['RevalLine']

/** Month-end revaluation (ADR 0033): the preview lists what would change and writes nothing; Post writes one entry and its reversal the next day. */
export default function Revaluation() {
  const qc = useQueryClient()
  const canPost = useMe().can('journal.post')
  const { companyId, picker } = useCompany()
  const [asOf, setAsOf] = useState(() => new Date().toISOString().slice(0, 10))
  const q = useQuery({
    queryKey: ['revaluation-preview', companyId, asOf], enabled: !!companyId && !!asOf, retry: false,
    queryFn: () => ok(api.GET('/fx/revaluation-preview', { params: { query: { company_id: companyId, as_of: asOf } } })),
  })
  const post = useMutation({
    mutationFn: () => ok(api.POST('/fx/revaluation', { body: { company_id: companyId, as_of: asOf } })),
    onSuccess: async (r) => {
      toast.success(`Revalued as of ${r.as_of}; reversed on ${r.reversal_date}`)
      await qc.invalidateQueries({ queryKey: ['revaluation-preview'] })
    },
  })
  const p = q.data
  const base = p?.base_currency ?? 'INR'
  const money = (v: string) => formatMoney(v, base)
  const columns: GridColumn<Line>[] = [
    { id: 'number', header: 'Invoice', kind: 'mono', value: (l) => l.number },
    { id: 'party', header: 'Customer or supplier', value: (l) => l.party },
    { id: 'open', header: 'Open', kind: 'amount', value: (l) => `${l.open} ${l.currency}` },
    { id: 'rates', header: 'Booked rate, current rate', value: (l) => `${formatRate(l.booked_rate)}, ${formatRate(l.current_rate)}` },
    { id: 'bval', header: `Booked (${base})`, kind: 'amount', value: (l) => l.booked_base },
    { id: 'nval', header: `New value (${base})`, kind: 'amount', value: (l) => l.new_base },
    { id: 'diff', header: 'Difference', kind: 'amount', value: (l) => l.difference },
  ]
  const diff = Number(p?.difference_total ?? 0)
  return (
    <div className="space-y-6">
      <PageHeader title="Revaluation" description="Value open foreign-currency receivables and payables at the rate of a day. Posting writes one entry that day and its reversal the next day." />
      <GuidePanel topic={guide} />
      <FilterBar label="Revaluation filters">
        {picker && <FilterField label="Company" width="w-64">{picker}</FilterField>}
        <FilterField label="As of" width="w-44" className="grow-0"><DateField value={asOf} onChange={setAsOf} /></FilterField>
      </FilterBar>
      {q.error && <p role="alert" className="text-sm text-destructive">{q.error.message}</p>}
      <DataGrid cards caption="Open foreign-currency invoices" columns={columns} rows={p?.lines} getRowId={(l) => `${l.kind}-${l.invoice_id}`} loading={q.isFetching} columnPicker={false}
        empty={<EmptyState title="Nothing to revalue" hint="Posted invoices in a currency other than the base currency that are not fully settled appear here." />} />
      {p && p.lines.length > 0 && (
        <section aria-label="Revaluation total" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
          <dl className="grid gap-4 sm:grid-cols-3">
            <div><dt className="text-xs text-muted-foreground">Booked</dt><dd className="text-lg font-semibold tabular-nums">{money(p.booked_total)}</dd></div>
            <div><dt className="text-xs text-muted-foreground">Value at {asOf}</dt><dd className="text-lg font-semibold tabular-nums">{money(p.new_total)}</dd></div>
            <div><dt className="text-xs text-muted-foreground">{diff < 0 ? 'Unrealised loss' : 'Unrealised gain'}</dt><dd className="text-lg font-semibold tabular-nums" data-testid="reval-total">{money(String(Math.abs(diff)))}</dd></div>
          </dl>
          {p.already_posted && <p role="status" className="text-sm text-muted-foreground">This day was already revalued (<Link className="underline" to={`/journal-entries/${p.already_posted}`}>entry</Link>).</p>}
          {!p.accounts_configured && <p className="text-sm text-warning">Set the receivable, payable, exchange gain and exchange loss accounts in <Link className="underline" to="/finance-settings">Finance settings</Link> before posting.</p>}
          {post.error && <p role="alert" className="text-sm text-destructive">{post.error.message}</p>}
          <div className="flex flex-wrap items-center justify-end gap-3">
            <p className="text-xs text-muted-foreground">Nothing is posted until you press the button.</p>
            <Button type="button" disabled={!canPost || post.isPending || !p.accounts_configured || !!p.already_posted} onClick={() => post.mutate()}>Post revaluation</Button>
          </div>
        </section>
      )}
    </div>
  )
}
