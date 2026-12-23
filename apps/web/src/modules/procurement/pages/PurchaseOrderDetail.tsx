import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check } from 'lucide-react'
import { useState } from 'react'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { ErrorState, MessageStrip, Section, StatusBadge } from '@/components/page'
import { CustomFieldDetails, AnchorBar, RecordHeader, RecordSection } from '@/components/record'
import { customColumns, useCustomFields, type FieldDef } from '@/components/custom-fields-lib'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { ApprovalTimeline } from '@/components/approval-timeline'
import { Textarea } from '@/components/ui/textarea'
import { formatDate, formatDateTime, formatMoney } from '@/lib/format'
import { cn } from '@/lib/utils'
import ReceiveGoods from './ReceiveGoods'
import { PartnerStatus } from './PartnerStatus'
import { partnerSummary, usePoPartner, type ShipSuggestion } from '@/lib/po-partner'
import { PrintButton, PrintSheet } from '@/components/print'
import { EmailButton, SentEmails } from '@/components/email-document'
import { fxFacts } from '@/components/doc-rate'
import { ProductCell } from '@/components/cells'
import { PO_LINES, useDocumentSigners } from '@/lib/signers'

type Order = components['schemas']['PurchaseOrder']
type Line = Order['lines'][number]

/** The life of an order. A cancelled order leaves this path, so it is shown as a state, not a step. */
const STEPS = [
  { status: 'draft', label: 'Draft' },
  { status: 'approved', label: 'Approved' },
  { status: 'partially_received', label: 'Receiving' },
  { status: 'received', label: 'Received' },
]

function Stepper({ status }: { status: string }) {
  if (status === 'cancelled') return <p className="rounded-card border border-destructive/30 bg-destructive-soft px-4 py-2.5 text-sm text-destructive">This order was cancelled. No further changes are possible.</p>
  const current = Math.max(0, STEPS.findIndex((s) => s.status === status))
  return (
    <ol aria-label="Order progress" className="flex flex-wrap items-center gap-x-2 gap-y-2 text-sm">
      {STEPS.map((s, i) => {
        const done = i < current || status === 'received'
        const active = i === current && status !== 'received'
        return (
          <li key={s.status} aria-current={active ? 'step' : undefined} className="flex items-center gap-2">
            <span className={cn('grid size-6 place-items-center rounded-full border text-xs font-semibold',
              done && 'border-success bg-success text-white', active && 'border-brass bg-brass text-brass-foreground', !done && !active && 'text-muted-foreground')}>
              {done ? <Check className="size-3.5" aria-hidden /> : i + 1}
              <span className="sr-only">{done ? ' (done)' : active ? ' (current)' : ''}</span>
            </span>
            <span className={cn(active ? 'font-semibold' : done ? 'text-foreground' : 'text-muted-foreground')}>{s.label}</span>
            {i < STEPS.length - 1 && <span aria-hidden className={cn('mx-1 h-px w-8 sm:w-12', i < current ? 'bg-success' : 'bg-border')} />}
          </li>
        )
      })}
    </ol>
  )
}

const lineColumns = (currency: string, defs?: FieldDef[]): GridColumn<Line>[] => [
  { id: 'no', header: '#', kind: 'number', value: (l) => l.line_no },
  { id: 'product', header: 'Product', value: (l) => l.product_name, render: (l) => <ProductCell name={l.product_name} sku={l.sku} /> },
  { id: 'qty', header: 'Quantity', kind: 'number', value: (l) => `${l.quantity} ${l.unit_code}`,
    render: (l) => <span>{l.quantity} {l.unit_code}{l.unit_code !== l.base_unit_code && <span className="block text-xs text-muted-foreground">= {l.base_quantity} {l.base_unit_code}</span>}</span> },
  { id: 'received', header: 'Received', kind: 'number', value: (l) => `${l.received_quantity} ${l.base_unit_code}` },
  { id: 'price', header: 'Unit price', kind: 'money', value: (l) => l.unit_price, currency: () => currency },
  { id: 'tax', header: 'Tax', kind: 'money', value: (l) => l.tax_amount, currency: () => currency, render: (l) => <span>{formatMoney(l.tax_amount, currency)} <span className="text-xs text-muted-foreground">({l.tax_rate}%)</span></span> },
  { id: 'total', header: 'Line total', kind: 'money', value: (l) => l.line_total, currency: () => currency },
  ...customColumns<Line>(defs),
]

export default function PurchaseOrderDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const [confirmCancel, setConfirmCancel] = useState(false)
  const [sendingBack, setSendingBack] = useState(false)
  const defs = useCustomFields('purchase_order')
  const lineDefs = useCustomFields('purchase_order_line')
  const [reason, setReason] = useState('')
  const [suggestion, setSuggestion] = useState<ShipSuggestion>()
  const partner = usePoPartner(id)
  const order = useQuery({ queryKey: ['purchase-order', id], queryFn: () => ok(api.GET('/purchase-orders/{id}', { params: { path: { id } } })) })
  const { signatures } = useDocumentSigners('purchase-order', id, PO_LINES)
  const approval = useQuery({ queryKey: ['purchase-order', id, 'approval'], queryFn: () => ok(api.GET('/purchase-orders/{id}/approval', { params: { path: { id } } })) })
  const act = useMutation({
    mutationFn: async (action: 'approve' | 'cancel') => {
      const path = action === 'approve' ? '/purchase-orders/{id}/approve' : '/purchase-orders/{id}/cancel'
      await done(api.POST(path, { params: { path: { id } } }))
    },
    onSuccess: async () => {
      setConfirmCancel(false)
      await qc.invalidateQueries({ queryKey: ['purchase-order', id] })
      await qc.invalidateQueries({ queryKey: ['approvals-inbox'] })
      await qc.invalidateQueries({ queryKey: ['purchase-orders'] })
    },
  })

  const sendBack = useMutation({
    mutationFn: () => ok(api.POST('/purchase-orders/{id}/send-back', { params: { path: { id } }, body: { reason } })),
    onSuccess: async () => {
      setSendingBack(false)
      setReason('')
      await qc.invalidateQueries({ queryKey: ['purchase-order', id] })
      await qc.invalidateQueries({ queryKey: ['approvals-inbox'] })
      await qc.invalidateQueries({ queryKey: ['purchase-orders'] })
    },
  })

  if (order.isPending) return <div className="space-y-4" role="status" aria-label="Loading order"><Skeleton className="h-10 w-72" /><Skeleton className="h-24 w-full" /><Skeleton className="h-64 w-full" /></div>
  if (order.error) return <ErrorState error={order.error} onRetry={() => order.refetch()} />
  const o = order.data
  // The server applies the approval policy; the page only shows its answer.
  const canApprove = approval.data?.can_act ?? false
  const why = approval.data?.reason ?? undefined
  const sentBack = approval.data?.sent_back ?? undefined
  const decided = approval.data?.steps.some((st) => st.decided_by) ?? false
  const money = (v: string) => formatMoney(v, o.currency)
  const showApprovals = !!approval.data && (o.status === 'draft' || decided) && o.status !== 'cancelled'
  const canSeeReceiving = o.status === 'approved' || o.status === 'partially_received' || o.status === 'received'
  const sections = [{ id: 'overview', label: 'Overview' }, { id: 'items', label: 'Items' },
    ...(showApprovals ? [{ id: 'approvals', label: 'Approvals' }] : []), ...(canSeeReceiving ? [{ id: 'receiving', label: 'Receiving' }] : [])]

  return (
    <div className="space-y-6">
      <RecordHeader
        title={<>{o.number} <StatusBadge status={o.status} /></>}
        actions={<>
          <PrintButton label={`Purchase order ${o.number}`} /><EmailButton docType="purchase_order" docId={id} />
          {o.status === 'draft' && (
            <>
              <Button variant="outline" render={<Link to={`/purchase-orders/${id}/edit`} />}>Edit</Button>
              <Button onClick={() => act.mutate('approve')} disabled={act.isPending || !canApprove}
                title={why}>Approve</Button>
              {canApprove && <Button variant="outline" onClick={() => { sendBack.reset(); setSendingBack(true) }}>Send back</Button>}
            </>
          )}
          {(o.status === 'draft' || o.status === 'approved') && (
            <Button variant="outline" onClick={() => setConfirmCancel(true)} disabled={act.isPending}>Cancel order</Button>
          )}
        </>}
        facts={[
          { label: `Total, ${o.currency}`, value: <span className="text-lg tabular-nums">{money(o.total)}</span> },
          { label: 'Supplier', value: o.supplier_name },
          { label: 'Company', value: o.company_name },
          { label: 'Deliver to warehouse', value: o.warehouse_code },
          { label: 'Order date', value: formatDate(o.order_date) },
          { label: 'Expected by', value: o.expected_date ? formatDate(o.expected_date) : 'Not set' },
          ...fxFacts(o),
          ...(partnerSummary(partner.data) ? [{ label: 'Supplier on Atlas', value: partnerSummary(partner.data) }] : []),
        ]} />

      {o.status === 'draft' && sentBack && (
        <MessageStrip tone="warning" title={`Sent back by ${sentBack.by_name ?? 'an approver'}, ${formatDateTime(sentBack.at)}`}>
          {sentBack.reason}. Edit the order to put it back in the approvers' inboxes.
        </MessageStrip>
      )}
      {o.status === 'draft' && why && !sentBack && <p className="text-sm text-muted-foreground">{why}</p>}
      {act.error && <p role="alert" className="text-sm text-destructive">{act.error.message}</p>}

      <AnchorBar items={sections} title={<>{o.number} <StatusBadge status={o.status} /></>} />

      <div id="overview" className="scroll-mt-14 space-y-6">
      <Stepper status={o.status} />

      {showApprovals && approval.data && (
        <RecordSection id="approvals" title="Approvals">
          <ol className="divide-y text-sm">
            {approval.data.steps.map((st) => (
              <li key={st.step_no} className="flex flex-wrap items-center justify-between gap-2 py-2.5">
                <span><span className="font-medium">Step {st.step_no}</span>{st.role_name && <span className="text-muted-foreground"> as {st.role_name}</span>}</span>
                <span className={st.decided_by ? 'text-success' : 'text-muted-foreground'}>
                  {st.decided_by ? `Approved by ${st.decided_by_name ?? 'a user'}, ${formatDateTime(st.decided_at!)}` : 'Waiting'}
                </span>
              </li>
            ))}
          </ol>
        </RecordSection>
      )}

      <ApprovalTimeline docType="purchase_order" id={id} />

      {((defs.data ?? []).some((f) => f.active) || Object.keys(o.extensions).length > 0) && (
        <RecordSection title="Custom fields"><CustomFieldDetails defs={defs.data} extensions={o.extensions} /></RecordSection>
      )}

      {o.notes && <p className="rounded-card bg-muted px-5 py-3 text-sm"><span className="text-muted-foreground">Notes </span>{o.notes}</p>}

      </div>

      <div id="items" className="scroll-mt-14">
      <Section title="Items" description={`${o.lines.length} ${o.lines.length === 1 ? 'line' : 'lines'}`}>
        <DataGrid caption="Order items" columns={lineColumns(o.currency, lineDefs.data)} rows={o.lines} getRowId={(l) => l.id} />
        <dl aria-label="Order totals" className="ml-auto grid max-w-xs grid-cols-[1fr_auto] gap-x-8 gap-y-1 text-sm">
          <dt className="text-muted-foreground">Subtotal</dt><dd className="text-right tabular-nums">{money(o.subtotal)}</dd>
          <dt className="text-muted-foreground">Tax</dt><dd className="text-right tabular-nums">{money(o.tax_total)}</dd>
          <dt className="border-t pt-1 font-semibold">Total</dt><dd className="border-t pt-1 text-right font-semibold tabular-nums">{money(o.total)}</dd>
        </dl>
      </Section>
      </div>

      <PartnerStatus id={id} status={o.status} onSuggest={setSuggestion} />

      <div id="receiving" className="scroll-mt-14"><ReceiveGoods order={o} suggested={suggestion} /></div>

      <SentEmails docType="purchase_order" docId={id} />
      <PrintSheet docType="purchase_order" title="Purchase order" number={o.number} date={formatDate(o.order_date)}
        parties={[{ label: 'Supplier', lines: [o.supplier_name] }, { label: 'Deliver to', lines: [o.company_name, o.warehouse_code] }]}
        facts={[['Currency', o.currency], ['Expected by', o.expected_date ? formatDate(o.expected_date) : null]]}
        columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }, { header: 'Unit price', align: 'right' }, { header: 'Tax', align: 'right' }, { header: 'Line total', align: 'right' }]}
        rows={o.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${l.quantity} ${l.unit_code}`, money(l.unit_price), `${money(l.tax_amount)} (${l.tax_rate}%)`, money(l.line_total)])}
        totals={[['Subtotal', money(o.subtotal)], ['Tax', money(o.tax_total)], ['Total', money(o.total)]]}
        notes={o.notes} signatures={signatures} />

      <FormDialog title={`Send back ${o.number}`} description="The creator sees your reason on the order. Decisions recorded so far are cleared, and the order returns to the approvers once it is edited."
        open={sendingBack} onOpenChange={setSendingBack} onSubmit={() => sendBack.mutate()} pending={sendBack.isPending} error={sendBack.error} submitLabel="Send back">
        <Field label="Reason" htmlFor="send-back-reason" hint="1 to 500 characters.">
          <Textarea id="send-back-reason" value={reason} maxLength={500} required onChange={(e) => setReason(e.target.value)} />
        </Field>
      </FormDialog>

      <AlertDialog open={confirmCancel} onOpenChange={setConfirmCancel}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Cancel {o.number}?</AlertDialogTitle>
            <AlertDialogDescription>The order is closed for good. Nothing can be received against it afterwards.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep order</AlertDialogCancel>
            <AlertDialogAction onClick={(e) => { e.preventDefault(); act.mutate('cancel') }} disabled={act.isPending}>Cancel order</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
