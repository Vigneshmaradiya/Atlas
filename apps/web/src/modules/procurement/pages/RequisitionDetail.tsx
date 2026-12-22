import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { allPages } from '@/api/all-pages'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { CustomFieldInputs } from '@/components/custom-fields'
import { extensionsBody, useCustomFields, type CustomValues } from '@/components/custom-fields-lib'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { AnchorBar, RecordHeader } from '@/components/record'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { ApprovalTimeline } from '@/components/approval-timeline'
import { Textarea } from '@/components/ui/textarea'
import { PrintButton, PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'
import { formatAmount, formatDate, formatDateTime, formatQty } from '@/lib/format'
import { useMe } from '@/shell/me'
import { ProductCell } from '@/components/cells'

type Req = components['schemas']['Requisition']
type Line = Req['lines'][number]

const COLUMNS: GridColumn<Line>[] = [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}` },
  { id: 'notes', header: 'Note', value: (l) => l.notes ?? '' },
]

type Price = { unit_price: string; tax_rate: string }

export default function RequisitionDetail() {
  const { id = '' } = useParams()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const { can, me } = useMe()
  const [rejecting, setRejecting] = useState(false)
  const [reason, setReason] = useState('')
  const [converting, setConverting] = useState(false)
  const [supplierId, setSupplierId] = useState('')
  const [prices, setPrices] = useState<Record<string, Price>>({})
  const defs = useCustomFields('purchase_order')
  const [ext, setExt] = useState<CustomValues>({})

  const { signatures } = useDocumentSigners('requisition', id, [{ label: 'Requested by', action: 'prepared' }, { label: 'Approved by', action: 'approved' }])
  const req = useQuery({ queryKey: ['requisition', id], queryFn: () => ok(api.GET('/purchase-requisitions/{id}', { params: { path: { id } } })) })
  const suppliers = useQuery({
    queryKey: ['suppliers', 'options'],
    enabled: converting,
    queryFn: () => allPages((offset) => ok(api.GET('/suppliers', { params: { query: { active: true, limit: 200, offset, sort: 'name' } } }))),
  })
  const refresh = async () => {
    await qc.invalidateQueries({ queryKey: ['requisition', id] })
    await qc.invalidateQueries({ queryKey: ['requisitions'] })
  }
  const act = useMutation({
    mutationFn: (action: 'submit' | 'approve' | 'cancel') => ok(api.POST(`/purchase-requisitions/{id}/${action}`, { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const reject = useMutation({
    mutationFn: () => ok(api.POST('/purchase-requisitions/{id}/reject', { params: { path: { id } }, body: { reason } })),
    onSuccess: async () => { setRejecting(false); setReason(''); await refresh() },
  })
  const convert = useMutation({
    mutationFn: () => ok(api.POST('/purchase-requisitions/{id}/convert', {
      params: { path: { id } },
      body: {
        supplier_id: supplierId || suppliers.data?.[0]?.id || '',
        extensions: extensionsBody(defs.data, ext, undefined),
        prices: (req.data?.lines ?? []).map((l) => ({
          requisition_line_id: l.id,
          unit_price: prices[l.id]?.unit_price ?? '',
          tax_rate: prices[l.id]?.tax_rate || null,
        })),
      },
    })),
    onSuccess: async (po) => {
      await refresh()
      await qc.invalidateQueries({ queryKey: ['purchase-orders'] })
      navigate(`/purchase-orders/${po.id}`)
    },
  })

  if (req.isPending) return <div className="space-y-4" role="status" aria-label="Loading requisition"><Skeleton className="h-10 w-72" /><Skeleton className="h-24 w-full" /><Skeleton className="h-64 w-full" /></div>
  if (req.error) return <ErrorState error={req.error} onRetry={() => req.refetch()} />
  const r = req.data
  const busy = act.isPending
  const supplierOptions = (suppliers.data ?? []).map((s) => ({ value: s.id, label: `${s.name} (${s.code})` }))
  // The server refuses the creator approving their own; the page only hides what cannot work for this role.
  const canDecide = can('requisition.approve')
  const canWrite = can('requisition.write')

  return (
    <div className="space-y-6">
      <RecordHeader
        title={<>{r.number} <StatusBadge status={r.status} /></>}
        actions={<>
          <PrintButton label={`Requisition ${r.number}`} />
          {r.status === 'draft' && canWrite && <>
            <Button variant="outline" render={<Link to={`/requisitions/${id}/edit`} />}>Edit</Button>
            <Button onClick={() => act.mutate('submit')} disabled={busy}>Submit for approval</Button>
          </>}
          {r.status === 'submitted' && canDecide && <>
            {!r.approvals.some((a) => a.approved_by === me?.user_id) && <Button onClick={() => act.mutate('approve')} disabled={busy}>Approve</Button>}
            <Button variant="outline" onClick={() => { reject.reset(); setRejecting(true) }}>Reject</Button>
          </>}
          {r.status === 'approved' && can('purchase_order.write') && (
            <Button onClick={() => { convert.reset(); setConverting(true) }}>Convert to purchase order</Button>
          )}
          {['draft', 'submitted', 'approved'].includes(r.status) && (canWrite || canDecide) && (
            <Button variant="outline" onClick={() => act.mutate('cancel')} disabled={busy}>Cancel requisition</Button>
          )}
        </>}
        facts={[
          { label: 'Company', value: r.company_name },
          { label: 'Deliver to warehouse', value: r.warehouse_code },
          { label: 'Needed by', value: r.needed_by ? formatDate(r.needed_by) : 'Not set' },
          { label: 'Created', value: formatDateTime(r.created_at) },
          ...(r.estimated_amount ? [{ label: 'Estimated amount', value: formatAmount(r.estimated_amount) }] : []),
          ...(r.purchase_order_id ? [{ label: 'Purchase order', value: <Link className="underline-offset-4 hover:underline" to={`/purchase-orders/${r.purchase_order_id}`}>{r.purchase_order_number}</Link> }] : []),
        ]} />

      {r.status === 'rejected' && (
        <MessageStrip tone="warning" title={`Rejected, ${r.decided_at ? formatDateTime(r.decided_at) : ''}`}>{r.decision_reason}</MessageStrip>
      )}
      {r.status !== 'draft' && (
        <section aria-label="Approval progress" className="rounded-card border px-4 py-3 text-sm">
          <h2 className="font-semibold">Approval {r.approvals.length} of {r.approvals_required}</h2>
          <ol className="mt-2 space-y-1">
            {Array.from({ length: r.approvals_required }, (_, i) => {
              const a = r.approvals[i]
              return (
                <li key={i} className={a ? '' : 'text-muted-foreground'}>
                  Step {i + 1}: {a ? `approved by ${a.approved_by_name ?? 'a user'}, ${formatDateTime(a.approved_at)}` : r.status === 'submitted' ? 'waiting for someone other than the creator and earlier approvers' : 'not given'}
                </li>
              )
            })}
          </ol>
        </section>
      )}
      {r.status !== 'draft' && <ApprovalTimeline docType="requisition" id={id} />}
      {act.error && <p role="alert" className="text-sm text-destructive">{act.error.message}</p>}
      <AnchorBar items={[{ id: 'items', label: 'Items' }]} title={<>{r.number} <StatusBadge status={r.status} /></>} />
      {r.reason && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Reason </span>{r.reason}</p>}

      <div id="items" className="scroll-mt-14">
        <Section title="Items" description={`${r.lines.length} ${r.lines.length === 1 ? 'line' : 'lines'}`}>
          <DataGrid caption="Requisition items" columns={COLUMNS} rows={r.lines} getRowId={(l) => l.id} columnPicker={false} />
        </Section>
      </div>

      <PrintSheet docType="requisition" title="Purchase requisition" number={r.number} date={formatDate(r.created_at)}
        facts={[['Company', r.company_name], ['Deliver to', r.warehouse_code], ['Needed by', r.needed_by ? formatDate(r.needed_by) : null], ['Status', r.status],
          ['Estimated amount', r.estimated_amount ? formatAmount(r.estimated_amount) : null], ['Purchase order', r.purchase_order_number]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }, { header: 'Note' }]}
        rows={r.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${formatQty(l.quantity)} ${l.unit_code}`, l.notes])}
        notes={r.reason} signatures={signatures} />

      <FormDialog title={`Reject ${r.number}`} description="The requester sees your reason."
        open={rejecting} onOpenChange={setRejecting} onSubmit={() => reject.mutate()} pending={reject.isPending} error={reject.error} submitLabel="Reject">
        <Field label="Reason" htmlFor="reject-reason" hint="1 to 500 characters.">
          <Textarea id="reject-reason" value={reason} maxLength={500} required onChange={(e) => setReason(e.target.value)} />
        </Field>
      </FormDialog>

      <FormDialog title={`Convert ${r.number} to a purchase order`} description="Creates one draft order from every line. Give the supplier and a price for each line."
        open={converting} onOpenChange={setConverting} onSubmit={() => convert.mutate()} pending={convert.isPending} error={convert.error} submitLabel="Create draft order" disabled={supplierOptions.length === 0}>
        <Field label="Supplier" htmlFor="convert-supplier">
          <OptionSelect label="Supplier" className="w-full" value={supplierId || supplierOptions[0]?.value || ''} onChange={setSupplierId} options={supplierOptions} />
        </Field>
        {r.lines.map((l) => (
          <div key={l.id} className="grid grid-cols-[minmax(0,1fr)_7rem_5rem] items-end gap-2">
            <span className="truncate text-sm">{l.line_no}. {l.product_name} <span className="text-muted-foreground">x {l.quantity} {l.unit_code}</span></span>
            <Input aria-label={`Unit price ${l.line_no}`} placeholder="Unit price" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?" required
              value={prices[l.id]?.unit_price ?? ''} onChange={(e) => setPrices((p) => ({ ...p, [l.id]: { tax_rate: '', ...p[l.id], unit_price: e.target.value } }))} />
            <Input aria-label={`Tax % ${l.line_no}`} placeholder="Tax %" inputMode="decimal" pattern="[0-9]{1,3}(\.[0-9]{1,2})?"
              value={prices[l.id]?.tax_rate ?? ''} onChange={(e) => setPrices((p) => ({ ...p, [l.id]: { unit_price: '', ...p[l.id], tax_rate: e.target.value } }))} />
          </div>
        ))}
        <CustomFieldInputs defs={defs.data} values={ext} onChange={setExt} />
      </FormDialog>
    </div>
  )
}
