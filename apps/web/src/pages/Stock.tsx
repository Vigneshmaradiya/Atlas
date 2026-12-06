import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { Button } from '@/components/ui/button'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import ReorderLevels from '@/pages/ReorderLevels'

const PAGE = 25

export default function Stock() {
  const [offset, setOffset] = useState(0)
  const balances = useQuery({
    queryKey: ['stock', 'balances'],
    queryFn: async () => {
      return ok(api.GET('/stock/balances'))
    },
  })
  const moves = useQuery({
    queryKey: ['stock', 'movements', offset],
    placeholderData: keepPreviousData,
    queryFn: async () => {
      return ok(api.GET('/stock/movements', { params: { query: { limit: PAGE, offset } } }))
    },
  })
  const total = moves.data?.total ?? 0
  return (
    <div className="space-y-8">
      <h1 className="text-xl font-semibold">Stock</h1>
      <ReorderLevels />
      <section className="space-y-2">
        <h2 className="font-semibold">Balances</h2>
        {balances.error && <p className="text-destructive">{balances.error.message}</p>}
        <Table>
          <TableHeader>
            <TableRow><TableHead>Company</TableHead><TableHead>Product</TableHead><TableHead>Warehouse</TableHead><TableHead className="text-right">On hand</TableHead></TableRow>
          </TableHeader>
          <TableBody>
            {balances.data?.map((b) => (
              <TableRow key={`${b.product_id}-${b.warehouse_id}`}>
                <TableCell>{b.company_name}</TableCell>
                <TableCell>{b.product_name} ({b.sku})</TableCell>
                <TableCell>{b.warehouse_code}</TableCell>
                <TableCell className="text-right">{b.quantity} {b.unit_code}</TableCell>
              </TableRow>
            ))}
            {balances.data?.length === 0 && <TableRow><TableCell colSpan={4} className="text-center text-muted-foreground">No stock yet. Receive goods against an approved purchase order.</TableCell></TableRow>}
          </TableBody>
        </Table>
      </section>
      <section className="space-y-2">
        <h2 className="font-semibold">Movement history</h2>
        {moves.error && <p className="text-destructive">{moves.error.message}</p>}
        <Table>
          <TableHeader>
            <TableRow><TableHead>When</TableHead><TableHead>Company</TableHead><TableHead>Product</TableHead><TableHead>Warehouse</TableHead><TableHead>Type</TableHead><TableHead className="text-right">Quantity</TableHead></TableRow>
          </TableHeader>
          <TableBody>
            {moves.data?.items.map((m) => (
              <TableRow key={m.id}>
                <TableCell>{new Date(m.created_at).toLocaleString()}</TableCell>
                <TableCell>{m.company_name}</TableCell>
                <TableCell>{m.sku}</TableCell>
                <TableCell>{m.warehouse_code}</TableCell>
                <TableCell>{m.movement_type} ({m.source_type.replace('_', ' ')})</TableCell>
                <TableCell className="text-right">{Number(m.quantity) > 0 ? '+' : ''}{m.quantity} {m.unit_code}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
        <div className="flex items-center gap-3 text-sm">
          <Button variant="outline" size="sm" disabled={offset === 0} onClick={() => setOffset(Math.max(0, offset - PAGE))}>Previous</Button>
          <span>{total === 0 ? 0 : offset + 1} to {Math.min(offset + PAGE, total)} of {total}</span>
          <Button variant="outline" size="sm" disabled={offset + PAGE >= total} onClick={() => setOffset(offset + PAGE)}>Next</Button>
        </div>
      </section>
    </div>
  )
}
