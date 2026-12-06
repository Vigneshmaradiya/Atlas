import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { message } from '@/lib/errors'

const PAGE = 25
const STATUSES = ['draft', 'approved', 'partially_received', 'received', 'cancelled']

export default function PurchaseOrders() {
  const [q, setQ] = useState('')
  const [status, setStatus] = useState('')
  const [offset, setOffset] = useState(0)
  const orders = useQuery({
    queryKey: ['purchase-orders', q, status, offset],
    placeholderData: keepPreviousData,
    queryFn: async () => {
      const { data, error, response } = await api.GET('/purchase-orders', {
        params: { query: { q: q || undefined, status: status || undefined, limit: PAGE, offset } },
      })
      if (!response.ok || !data) throw new Error(message(response.status, error?.error?.message))
      return data
    },
  })
  const total = orders.data?.total ?? 0
  return (
    <div className="space-y-6">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">Purchase orders</h1>
        <Button render={<Link to="/purchase-orders/new" />}>New purchase order</Button>
      </div>
      <div className="flex gap-3">
        <Input
          aria-label="Search purchase orders"
          className="w-72"
          placeholder="Search number or supplier"
          value={q}
          onChange={(e) => { setQ(e.target.value); setOffset(0) }}
        />
        <select
          aria-label="Filter by status"
          className="h-8 rounded-lg border bg-transparent px-2.5 text-sm"
          value={status}
          onChange={(e) => { setStatus(e.target.value); setOffset(0) }}
        >
          <option value="">All statuses</option>
          {STATUSES.map((s) => <option key={s} value={s}>{s.replace('_', ' ')}</option>)}
        </select>
      </div>
      {orders.isPending && <p>Loading…</p>}
      {orders.error && <p className="text-red-600">{orders.error.message}</p>}
      {orders.data && (
        <>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Number</TableHead>
                <TableHead>Company</TableHead>
                <TableHead>Supplier</TableHead>
                <TableHead>Warehouse</TableHead>
                <TableHead>Date</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="text-right">Total (incl. tax)</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {orders.data.items.map((o) => (
                <TableRow key={o.id}>
                  <TableCell className="font-mono">
                    <Link className="underline" to={`/purchase-orders/${o.id}`}>{o.number}</Link>
                  </TableCell>
                  <TableCell>{o.company_name}</TableCell>
                  <TableCell>{o.supplier_name}</TableCell>
                  <TableCell>{o.warehouse_code}</TableCell>
                  <TableCell>{o.order_date}</TableCell>
                  <TableCell>{o.status.replace('_', ' ')}</TableCell>
                  <TableCell className="text-right">{o.currency} {o.total}</TableCell>
                </TableRow>
              ))}
              {orders.data.items.length === 0 && (
                <TableRow><TableCell colSpan={7} className="text-center text-neutral-500">No purchase orders match.</TableCell></TableRow>
              )}
            </TableBody>
          </Table>
          <div className="flex items-center gap-3 text-sm">
            <Button variant="outline" size="sm" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>Previous</Button>
            <span>{total === 0 ? 0 : offset + 1}–{Math.min(offset + PAGE, total)} of {total}</span>
            <Button variant="outline" size="sm" disabled={offset + PAGE >= total} onClick={() => setOffset(offset + PAGE)}>Next</Button>
          </div>
        </>
      )}
    </div>
  )
}
