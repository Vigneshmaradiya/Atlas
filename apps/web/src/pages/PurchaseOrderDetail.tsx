import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useParams } from 'react-router'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'
import ReceiveGoods from '@/pages/ReceiveGoods'

export default function PurchaseOrderDetail() {
  const { id = '' } = useParams()
  const qc = useQueryClient()
  const order = useQuery({
    queryKey: ['purchase-order', id],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/purchase-orders/{id}', { params: { path: { id } } })
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const me = useQuery({
    queryKey: ['me'],
    queryFn: async () => (await api.GET('/me')).data,
  })
  const act = useMutation({
    mutationFn: async (action: 'approve' | 'cancel') => {
      const path = action === 'approve' ? '/purchase-orders/{id}/approve' : '/purchase-orders/{id}/cancel'
      const { error, response } = await api.POST(path, { params: { path: { id } } })
      if (!response.ok) throw new Error(message(response.status, error?.error?.message))
    },
    onSuccess: async () => {
      await qc.invalidateQueries({ queryKey: ['purchase-order', id] })
      await qc.invalidateQueries({ queryKey: ['purchase-orders'] })
    },
  })

  if (order.isPending) return <p>Loading…</p>
  if (order.error) return <p className="text-red-600">{order.error.message}</p>
  const o = order.data
  const ownOrder = me.data?.user_id === o.created_by
  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">
          {o.number} <span className="ml-2 text-sm font-normal text-neutral-500">{o.status.replace('_', ' ')}</span>
        </h1>
        <div className="flex gap-2">
          {o.status === 'draft' && (
            <>
              <Button variant="outline" render={<Link to={`/purchase-orders/${id}/edit`} />}>Edit</Button>
              <Button
                onClick={() => act.mutate('approve')}
                disabled={act.isPending || ownOrder}
                title={ownOrder ? 'Someone other than the creator must approve this order' : undefined}
              >
                Approve
              </Button>
            </>
          )}
          {(o.status === 'draft' || o.status === 'approved') && (
            <Button variant="outline" onClick={() => act.mutate('cancel')} disabled={act.isPending}>Cancel order</Button>
          )}
        </div>
      </div>
      {o.status === 'draft' && ownOrder && (
        <p className="text-sm text-neutral-500">You created this order, so someone else must approve it.</p>
      )}
      {act.error && <p className="text-sm text-red-600">{act.error.message}</p>}

      <dl className="grid grid-cols-2 gap-x-8 gap-y-1 text-sm sm:grid-cols-4">
        <div><dt className="text-neutral-500">Company</dt><dd>{o.company_name}</dd></div>
        <div><dt className="text-neutral-500">Supplier</dt><dd>{o.supplier_name}</dd></div>
        <div><dt className="text-neutral-500">Warehouse</dt><dd>{o.warehouse_code}</dd></div>
        <div><dt className="text-neutral-500">Order date</dt><dd>{o.order_date}</dd></div>
        <div><dt className="text-neutral-500">Expected</dt><dd>{o.expected_date ?? '—'}</dd></div>
      </dl>
      {o.notes && <p className="text-sm">{o.notes}</p>}

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>#</TableHead>
            <TableHead>Product</TableHead>
            <TableHead className="text-right">Quantity</TableHead>
            <TableHead className="text-right">Received</TableHead>
            <TableHead className="text-right">Unit price</TableHead>
            <TableHead className="text-right">Tax</TableHead>
            <TableHead className="text-right">Total</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {o.lines.map((l) => (
            <TableRow key={l.id}>
              <TableCell>{l.line_no}</TableCell>
              <TableCell>{l.sku} — {l.product_name}</TableCell>
              <TableCell className="text-right">
                {l.quantity} {l.unit_code}
                {l.unit_code !== l.base_unit_code && (
                  <span className="block text-xs text-neutral-500">= {l.base_quantity} {l.base_unit_code}</span>
                )}
              </TableCell>
              <TableCell className="text-right">{l.received_quantity} {l.base_unit_code}</TableCell>
              <TableCell className="text-right">{l.unit_price}</TableCell>
              <TableCell className="text-right">{l.tax_amount} <span className="text-xs text-neutral-500">({l.tax_rate}%)</span></TableCell>
              <TableCell className="text-right">{l.line_total}</TableCell>
            </TableRow>
          ))}
          <TableRow>
            <TableCell colSpan={6} className="text-right">Subtotal</TableCell>
            <TableCell className="text-right">{o.subtotal}</TableCell>
          </TableRow>
          <TableRow>
            <TableCell colSpan={6} className="text-right">Tax</TableCell>
            <TableCell className="text-right">{o.tax_total}</TableCell>
          </TableRow>
          <TableRow>
            <TableCell colSpan={6} className="text-right font-medium">Total ({o.currency})</TableCell>
            <TableCell className="text-right font-medium">{o.total}</TableCell>
          </TableRow>
        </TableBody>
      </Table>
      <ReceiveGoods order={o} />
    </div>
  )
}
