import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'

type Order = components['schemas']['PurchaseOrder']

/** Receipts of an order, plus (while goods are still due) a form to receive more. */
export default function ReceiveGoods({ order }: { order: Order }) {
  const qc = useQueryClient()
  const id = order.id
  const canReceive = order.status === 'approved' || order.status === 'partially_received'
  const [qty, setQty] = useState<Record<string, string>>({})
  const [notes, setNotes] = useState('')
  // One key per form fill: a double click or a network retry resends the SAME key, so the server
  // recognises it and adds no second receipt. It changes only after a success.
  const [key, setKey] = useState(() => crypto.randomUUID())
  // Reversing a receipt: which one, why, and its own retry key (same idea as above).
  const [reversing, setReversing] = useState<string | null>(null)
  const [reason, setReason] = useState('')
  const [reverseKey, setReverseKey] = useState(() => crypto.randomUUID())

  const receipts = useQuery({
    queryKey: ['receipts', id],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/purchase-orders/{id}/receipts', { params: { path: { id } } })
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })

  const receive = useMutation({
    mutationFn: async () => {
      const lines = order.lines
        .filter((l) => qty[l.id])
        .map((l) => ({ purchase_order_line_id: l.id, quantity: qty[l.id] }))
      const { error, response } = await api.POST('/purchase-orders/{id}/receipts', {
        params: { path: { id }, header: { 'Idempotency-Key': key } },
        body: { notes: notes || null, lines },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: async () => {
      setQty({})
      setNotes('')
      setKey(crypto.randomUUID())
      await Promise.all(
        [['purchase-order', id], ['purchase-orders'], ['receipts', id], ['stock']].map((k) => qc.invalidateQueries({ queryKey: k })),
      )
    },
  })
  const reverse = useMutation({
    mutationFn: async (receiptId: string) => {
      const { error, response } = await api.POST('/goods-receipts/{id}/reverse', {
        params: { path: { id: receiptId }, header: { 'Idempotency-Key': reverseKey } },
        body: { reason },
      })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: async () => {
      setReversing(null)
      setReason('')
      setReverseKey(crypto.randomUUID())
      await Promise.all(
        [['purchase-order', id], ['purchase-orders'], ['receipts', id], ['stock']].map((k) => qc.invalidateQueries({ queryKey: k })),
      )
    },
  })
  const submit = (e: FormEvent) => {
    e.preventDefault()
    receive.mutate()
  }
  const nothingEntered = !order.lines.some((l) => qty[l.id])

  return (
    <div className="space-y-6">
      {canReceive && (
        <form onSubmit={submit} className="space-y-3">
          <h2 className="font-semibold">Receive goods</h2>
          <p className="text-sm text-neutral-500">Quantities are in the product’s own unit. Leave a line empty if nothing arrived for it.</p>
          {order.lines.map((l) => {
            const left = Number(l.base_quantity) - Number(l.received_quantity) // display only; the server decides
            return (
              <div key={l.id} className="flex items-center gap-3 text-sm">
                <span className="w-64">{l.sku} — {l.product_name}</span>
                <span className="w-40 text-neutral-500">{left > 0 ? `${left} ${l.base_unit_code} left` : 'fully received'}</span>
                <Input
                  aria-label={`Receive quantity ${l.line_no}`}
                  className="w-28"
                  placeholder="Quantity"
                  inputMode="decimal"
                  pattern="[0-9]+(\.[0-9]{1,4})?"
                  disabled={left <= 0}
                  value={qty[l.id] ?? ''}
                  onChange={(e) => setQty({ ...qty, [l.id]: e.target.value })}
                />
              </div>
            )
          })}
          <Input aria-label="Receipt notes" className="max-w-md" placeholder="Notes (optional)" maxLength={1000} value={notes} onChange={(e) => setNotes(e.target.value)} />
          {receive.error && <p className="text-sm text-red-600">{receive.error.message}</p>}
          <Button type="submit" disabled={receive.isPending || nothingEntered}>Receive</Button>
        </form>
      )}

      {receipts.data && receipts.data.length > 0 && (
        <div className="space-y-2">
          <h2 className="font-semibold">Receipts</h2>
          <Table>
            <TableHeader>
              <TableRow><TableHead>Number</TableHead><TableHead>Received</TableHead><TableHead>Lines</TableHead><TableHead>Notes</TableHead><TableHead /></TableRow>
            </TableHeader>
            <TableBody>
              {receipts.data.map((r) => (
                <TableRow key={r.id}>
                  <TableCell className="font-mono">{r.number}</TableCell>
                  <TableCell>{new Date(r.received_at).toLocaleString()}</TableCell>
                  <TableCell>{r.lines.map((l) => `${l.sku} ${l.quantity} ${l.unit_code}`).join(', ')}</TableCell>
                  <TableCell>{r.notes}</TableCell>
                  <TableCell>
                    {r.reversed_at ? (
                      <span className="text-sm text-neutral-500">Reversed: {r.reversal_reason}</span>
                    ) : (
                      <Button variant="outline" size="sm" onClick={() => { setReversing(r.id); reverse.reset() }}>Reverse</Button>
                    )}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      )}
      {reversing && (
        <form
          className="flex flex-wrap items-center gap-3"
          onSubmit={(e) => { e.preventDefault(); reverse.mutate(reversing) }}
        >
          <Input aria-label="Reversal reason" className="w-80" placeholder="Why is this receipt being reversed?" required maxLength={500} value={reason} onChange={(e) => setReason(e.target.value)} />
          <Button type="submit" disabled={reverse.isPending}>Confirm reversal</Button>
          <Button type="button" variant="outline" onClick={() => setReversing(null)}>Keep receipt</Button>
          {reverse.error && <p className="w-full text-sm text-red-600">{reverse.error.message}</p>}
        </form>
      )}
      {receipts.error && <p className="text-sm text-red-600">{receipts.error.message}</p>}
    </div>
  )
}
