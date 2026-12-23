import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ErrorState, Section, StatusBadge } from '@/components/page'
import { RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'
import { EmailButton, SentEmails } from '@/components/email-document'
import { formatDate, formatMoney } from '@/lib/format'
import { useMe } from '@/shell/me'
import { fxFacts } from '@/components/doc-rate'
import { ProductCell } from '@/components/cells'

type Line = components['schemas']['SalesLine']
type Step = 'send' | 'accept' | 'reject' | 'expire'

const lineColumns = (currency: string): GridColumn<Line>[] => [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}` },
  { id: 'price', header: 'Unit price', kind: 'money', value: (l) => l.unit_price, currency: () => currency },
  { id: 'total', header: 'Line total', kind: 'money', value: (l) => l.line_total, currency: () => currency },
  { id: 'tax', header: 'Tax', kind: 'money', value: (l) => l.tax_amount, currency: () => currency, render: (l) => <span>{l.tax_amount}{l.tax_inclusive ? ' (incl.)' : ''}</span> },
]

export default function QuotationDetail() {
  const { id = '' } = useParams()
  const { can } = useMe()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { signatures } = useDocumentSigners('quotation', id, [{ label: 'Prepared by', action: 'prepared' }, { label: 'Authorised by', action: 'approved' }])
  const q = useQuery({ queryKey: ['quotation', id], queryFn: () => ok(api.GET('/quotations/{id}', { params: { path: { id } } })) })
  const invalidate = async () => {
    await qc.invalidateQueries({ queryKey: ['quotation', id] })
    await qc.invalidateQueries({ queryKey: ['quotations'] })
  }
  const step = useMutation({
    mutationFn: (s: Step) => ok(api.POST(`/quotations/{id}/${s}` as '/quotations/{id}/send', { params: { path: { id } } })),
    onSuccess: invalidate,
  })
  const makeOrder = useMutation({
    mutationFn: () => ok(api.POST('/quotations/{id}/sales-order', { params: { path: { id } } })),
    onSuccess: async (o) => { await invalidate(); await qc.invalidateQueries({ queryKey: ['sales-orders'] }); navigate(`/sales-orders/${o.id}`) },
  })

  if (q.isPending) return <div className="space-y-4" role="status" aria-label="Loading quotation"><Skeleton className="h-10 w-72" /><Skeleton className="h-64 w-full" /></div>
  if (q.error) return <ErrorState error={q.error} onRetry={() => q.refetch()} />
  const r = q.data
  const write = can('quotation.write')
  const busy = step.isPending || makeOrder.isPending
  const error = step.error ?? makeOrder.error
  return (
    <div className="space-y-6">
      <RecordHeader title={<>{r.number} <StatusBadge status={r.status} /></>}
        actions={<><PrintButton label={`Quotation ${r.number}`} /><EmailButton docType="quotation" docId={id} />{write && <>
          {r.status === 'draft' && <><Button variant="outline" render={<Link to={`/quotations/${id}/edit`} />}>Edit</Button>
            <Button disabled={busy} onClick={() => step.mutate('send')}>Mark as sent</Button></>}
          {r.status === 'sent' && <>
            <Button disabled={busy} onClick={() => step.mutate('accept')}>Customer accepted</Button>
            <Button variant="outline" disabled={busy} onClick={() => step.mutate('reject')}>Customer rejected</Button>
            <Button variant="outline" disabled={busy} onClick={() => step.mutate('expire')}>Mark expired</Button></>}
          {r.status === 'accepted' && !r.sales_order_id && can('sales_order.write') && <Button disabled={busy} onClick={() => makeOrder.mutate()}>Make sales order</Button>}
          {r.sales_order_id && can('sales_order.read') && <Button variant="outline" render={<Link to={`/sales-orders/${r.sales_order_id}`} />}>Open sales order</Button>}
        </>}</>}
        facts={[
          { label: `Total, ${r.currency}`, value: <span className="text-lg tabular-nums">{formatMoney(r.total, r.currency)}</span> },
          { label: 'Customer', value: r.customer_name },
          { label: 'Ship from warehouse', value: r.warehouse_code },
          { label: 'Quotation date', value: formatDate(r.quote_date) },
          { label: 'Valid until', value: r.valid_until ? formatDate(r.valid_until) : 'Not set' },
          ...fxFacts(r),
        ]} />
      {error && <p role="alert" className="text-sm text-destructive">{error.message}</p>}
      {r.notes && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{r.notes}</p>}
      <Section title="Items" description={`${r.lines.length} ${r.lines.length === 1 ? 'line' : 'lines'}. Tax per line is computed by the server; an inclusive price is gross.`}>
        <DataGrid caption="Quotation items" columns={lineColumns(r.currency)} rows={r.lines} getRowId={(l) => l.id} columnPicker={false} />
      </Section>
      <SentEmails docType="quotation" docId={id} />
      <PrintSheet docType="quotation" title="Quotation" number={r.number} date={formatDate(r.quote_date)}
        parties={[{ label: 'Customer', lines: [r.customer_name] }]}
        facts={[['Currency', r.currency], ['Valid until', r.valid_until ? formatDate(r.valid_until) : null], ['Ship from', r.warehouse_code]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }, { header: 'Unit price', align: 'right' }, { header: 'Line total', align: 'right' }]}
        rows={r.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${l.quantity} ${l.unit_code}`, formatMoney(l.unit_price, r.currency), formatMoney(l.line_total, r.currency)])}
        totals={[['Total', formatMoney(r.total, r.currency)]]}
        notes={r.notes} signatures={[...signatures, 'Customer acceptance']} />
    </div>
  )
}
