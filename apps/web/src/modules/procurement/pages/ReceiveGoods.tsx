import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { ok, done } from '@/api/call'
import type { components } from '@/api/schema'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, Section } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { RelatedDocuments } from '@/components/related-documents'
import { useStockJournalDocs } from '@/components/stock-journals'
import { formatDate, formatDateTime, formatQty } from '@/lib/format'
import type { ShipSuggestion } from '@/lib/po-partner'
import { ProductCell } from '@/components/cells'
import { PrintSheet } from '@/components/print'
import { useDocumentSigners } from '@/lib/signers'

type Order = components['schemas']['PurchaseOrder']
type Receipt = components['schemas']['GoodsReceipt']

/** The printed goods receipt note. It prints itself once its signers have loaded, so it is mounted only when someone asks. */
function ReceiptSheet({ receipt, order, onDone }: { receipt: Receipt; order: Order; onDone: () => void }) {
  const { signatures, ready } = useDocumentSigners('goods-receipt', receipt.id, [{ label: 'Received by', action: 'prepared' }])
  useEffect(() => {
    if (!ready) return
    const before = document.title
    document.title = `Goods receipt ${receipt.number}`
    const after = () => { document.title = before; onDone() }
    window.addEventListener('afterprint', after, { once: true })
    window.print()
    return () => window.removeEventListener('afterprint', after)
  }, [ready]) // eslint-disable-line react-hooks/exhaustive-deps -- print once per mount
  return (
    <PrintSheet exclusive docType="goods_receipt" title="Goods receipt" number={receipt.number} date={formatDate(receipt.received_at)}
      parties={[{ label: 'Supplier', lines: [order.supplier_name] }, { label: 'Purchase order', lines: [receipt.po_number] }]}
      facts={[['Warehouse', receipt.warehouse_code], ['Status', receipt.reversed_at ? `Reversed: ${receipt.reversal_reason ?? ''}` : null]]}
      columns={[{ header: '#' }, { header: 'Product' }, { header: 'Quantity', align: 'right' }]}
      rows={receipt.lines.map((l) => [l.line_no, `${l.product_name} (${l.sku})`, `${formatQty(l.quantity)} ${l.unit_code}`])}
      notes={receipt.notes} signatures={signatures} />
  )
}

/** Receipts of an order, plus (while goods are still due) a form to receive more. */
export default function ReceiveGoods({ order, suggested }: { order: Order; /** What the supplier's ship notice says; fills the form, nothing is received until the person submits. */ suggested?: ShipSuggestion }) {
  const qc = useQueryClient()
  const id = order.id
  const canReceive = order.status === 'approved' || order.status === 'partially_received'
  const [qty, setQty] = useState<Record<string, string>>({})
  const [notes, setNotes] = useState('')
  const [applied, setApplied] = useState(suggested)
  if (suggested !== applied) { // a new ship notice suggestion fills the form (state set while rendering, React's way to react to a changed prop)
    setApplied(suggested)
    if (suggested) setQty(Object.fromEntries(suggested.flatMap((s) => { const l = order.lines.find((x) => x.line_no === s.line_no); return l ? [[l.id, String(Number(s.quantity) * Number(l.uom_factor))]] : [] })))
  }
  // One key per form fill: a double click or a network retry resends the SAME key, so the server
  // recognises it and adds no second receipt. It changes only after a success.
  const [key, setKey] = useState(() => crypto.randomUUID())
  // Reversing a receipt: which one, why, and its own retry key (same idea as above).
  const [reversing, setReversing] = useState<string | null>(null)
  const [reason, setReason] = useState('')
  const [reverseKey, setReverseKey] = useState(() => crypto.randomUUID())
  // The receipt being printed; a new count remounts the sheet so a second click prints again.
  const [printing, setPrinting] = useState<{ receipt: Receipt; n: number } | null>(null)

  const receipts = useQuery({
    queryKey: ['receipts', id],
    queryFn: async () => {
      return ok(api.GET('/purchase-orders/{id}/receipts', { params: { path: { id } } }))
    },
  })

  const journals = useStockJournalDocs('goods_receipt', (receipts.data ?? []).map((r) => r.id))
  const receive = useMutation({
    mutationFn: async () => {
      const lines = order.lines
        .filter((l) => qty[l.id])
        .map((l) => ({ purchase_order_line_id: l.id, quantity: qty[l.id] }))
      await done(api.POST('/purchase-orders/{id}/receipts', {
        params: { path: { id }, header: { 'Idempotency-Key': key } },
        body: { notes: notes || null, lines },
      }))
    },
    onSuccess: async () => {
      setQty({})
      setNotes('')
      setKey(crypto.randomUUID())
      await Promise.all(
        [['purchase-order', id], ['purchase-orders'], ['receipts', id], ['stock'], ['stock-journals']].map((k) => qc.invalidateQueries({ queryKey: k })),
      )
    },
  })
  const reverse = useMutation({
    mutationFn: async (receiptId: string) => {
      await done(api.POST('/goods-receipts/{id}/reverse', {
        params: { path: { id: receiptId }, header: { 'Idempotency-Key': reverseKey } },
        body: { reason },
      }))
    },
    onSuccess: async () => {
      setReversing(null)
      setReason('')
      setReverseKey(crypto.randomUUID())
      await Promise.all(
        [['purchase-order', id], ['purchase-orders'], ['receipts', id], ['stock'], ['stock-journals']].map((k) => qc.invalidateQueries({ queryKey: k })),
      )
    },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    receive.mutate()
  }
  const nothingEntered = !order.lines.some((l) => qty[l.id])

  const receiptColumns: GridColumn<Receipt>[] = [
    { id: 'number', header: 'Receipt', kind: 'mono', value: (r) => r.number },
    { id: 'received', header: 'Received', kind: 'datetime', value: (r) => r.received_at, render: (r) => formatDateTime(r.received_at) },
    { id: 'lines', header: 'Goods', value: (r) => r.lines.map((l) => `${l.sku} ${l.quantity} ${l.unit_code}`).join(', ') },
    { id: 'notes', header: 'Notes', value: (r) => r.notes },
    { id: 'print', header: '', value: () => '', render: (r) => <Button variant="ghost" size="sm" aria-label={`Print receipt ${r.number}`} onClick={() => setPrinting((p) => ({ receipt: r, n: (p?.n ?? 0) + 1 }))}>Print</Button> },
    { id: 'state', header: 'Status', value: (r) => (r.reversed_at ? 'Reversed' : 'Posted'),
      render: (r) => r.reversed_at
        ? <span className="flex flex-wrap items-center gap-2"><Badge variant="destructive">Reversed</Badge><span className="text-xs text-muted-foreground">{r.reversal_reason}</span></span>
        : <span className="flex items-center gap-2"><Badge variant="success">Posted</Badge><Button variant="ghost" size="sm" onClick={() => { setReversing(r.id); reverse.reset() }}>Reverse</Button></span> },
  ]

  return (
    <div className="space-y-8">
      {canReceive && (
        <Section title="Receive goods" description="Quantities are in the product's own unit. Leave a line empty if nothing arrived for it.">
          <form onSubmit={submit} className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
            <div className="space-y-2">
              {order.lines.map((l) => {
                const left = Number(l.base_quantity) - Number(l.received_quantity) // display only; the server decides
                return (
                  <div key={l.id} className="grid grid-cols-[minmax(0,1fr)_auto_7rem] items-center gap-4 border-b pb-2 text-sm last:border-0 last:pb-0">
                    <ProductCell name={l.product_name} sku={l.sku} />
                    <span className="text-muted-foreground">{left > 0 ? `${left} ${l.base_unit_code} left` : 'Fully received'}</span>
                    <Input aria-label={`Receive quantity ${l.line_no}`} placeholder="Quantity" inputMode="decimal" pattern="[0-9]+(\.[0-9]{1,4})?"
                      disabled={left <= 0} value={qty[l.id] ?? ''} onChange={(e) => setQty({ ...qty, [l.id]: e.target.value })} />
                  </div>
                )
              })}
            </div>
            <div className="flex flex-wrap items-center gap-3">
              <Input aria-label="Receipt notes" className="max-w-md flex-1" placeholder="Notes (optional)" maxLength={1000} value={notes} onChange={(e) => setNotes(e.target.value)} />
              <Button type="submit" disabled={receive.isPending || nothingEntered}>Receive</Button>
            </div>
            {receive.error && <p role="alert" className="text-sm text-destructive">{receive.error.message}</p>}
          </form>
        </Section>
      )}

      <Section title="Receipts" description="Goods received against this order. A reversal keeps the original and adds a counter-entry.">
        <DataGrid caption="Receipts" columns={receiptColumns} rows={receipts.data} getRowId={(r) => r.id} loading={receipts.isFetching} error={receipts.error} onRetry={() => receipts.refetch()}
          columnPicker={false} empty={<EmptyState title="Nothing received yet" hint={canReceive ? 'Record the first delivery above.' : undefined} />} />
      </Section>

      <RelatedDocuments after={journals} />
      {printing && <ReceiptSheet key={printing.n} receipt={printing.receipt} order={order} onDone={() => setPrinting(null)} />}

      <Dialog open={!!reversing} onOpenChange={(o) => !o && setReversing(null)}>
        <DialogContent>
          <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); if (reversing) reverse.mutate(reversing) }}>
            <DialogHeader>
              <DialogTitle>Reverse this receipt</DialogTitle>
              <DialogDescription>The stock it added is taken back out by counter-movements. The original entries stay in the ledger.</DialogDescription>
            </DialogHeader>
            <Input aria-label="Reversal reason" placeholder="Why is this receipt being reversed?" required maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} />
            {reverse.error && <p role="alert" className="text-sm text-destructive">{reverse.error.message}</p>}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setReversing(null)}>Keep receipt</Button>
              <Button type="submit" disabled={reverse.isPending}>Confirm reversal</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
