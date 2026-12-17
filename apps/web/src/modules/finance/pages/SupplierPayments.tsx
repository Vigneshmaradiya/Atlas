import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { EmptyState, PageHeader, Section, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'
import { Field } from '@/components/form'
import { useCompany } from '../CompanyPicker'
import { SettlementPreview } from '../SettlementPreview'
import { CodeChip } from '@/components/cells'

type Payment = components['schemas']['PaymentHeader']

const AMOUNT = '[0-9]+(\\.[0-9]{1,2})?'
const today = () => new Date().toISOString().slice(0, 10)

/** Payments of posted invoices, in full or in part. A draft payment is posted by someone other than its creator. */
export default function SupplierPayments() {
  const { can } = useMe()
  const qc = useQueryClient()
  const { companyId, picker } = useCompany()
  const [offset, setOffset] = useState(0)
  const [limit, setLimit] = useState(25)
  const list = useQuery({
    queryKey: ['supplier-payments', companyId, offset, limit], enabled: !!companyId, placeholderData: keepPreviousData,
    queryFn: () => ok(api.GET('/supplier-payments', { params: { query: { company_id: companyId, limit, offset } } })),
  })
  const open = useQuery({
    queryKey: ['supplier-invoices', companyId, 'open'], enabled: !!companyId,
    queryFn: () => ok(api.GET('/supplier-invoices', { params: { query: { company_id: companyId, status: 'posted', limit: 200 } } })),
  })
  const invoices = (open.data?.items ?? []).filter((i) => Number(i.open) > 0)
  const suppliers = [...new Map(invoices.map((i) => [i.supplier_id, i.supplier_name])).entries()].map(([value, label]) => ({ value, label }))
  const [pickedSupplier, setPickedSupplier] = useState('')
  const supplierId = suppliers.some((s) => s.value === pickedSupplier) ? pickedSupplier : suppliers[0]?.value || ''
  const mine = invoices.filter((i) => i.supplier_id === supplierId)
  const [date, setDate] = useState(today)
  const [reference, setReference] = useState('')
  const [amounts, setAmounts] = useState<Record<string, string>>({})
  const allocations = mine.filter((i) => Number(amounts[i.id] || 0) > 0).map((i) => ({ invoice_id: i.id, amount: amounts[i.id] }))

  const refresh = async () => { await qc.invalidateQueries({ queryKey: ['supplier-payments'] }); await qc.invalidateQueries({ queryKey: ['supplier-invoices'] }) }
  const create = useMutation({
    mutationFn: () => ok(api.POST('/supplier-payments', { body: { supplier_id: supplierId, payment_date: date, reference: reference || null, allocations } })),
    onSuccess: async () => { setAmounts({}); setReference(''); await refresh() },
  })
  const post = useMutation({
    mutationFn: (id: string) => ok(api.POST('/supplier-payments/{id}/post', { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const submit = (e: FormEvent) => { e.preventDefault(); create.mutate() }

  const columns: GridColumn<Payment>[] = [
    { id: 'number', header: 'Number', kind: 'mono', value: (r) => r.number },
    { id: 'supplier', header: 'Supplier', value: (r) => r.supplier_name },
    { id: 'date', header: 'Date', kind: 'date', value: (r) => r.payment_date },
    { id: 'ref', header: 'Reference', value: (r) => r.reference ?? '' },
    { id: 'amount', header: 'Amount', kind: 'amount', value: (r) => `${r.amount} ${r.currency}` },
    { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
    { id: 'act', header: '', value: () => '', render: (r) => r.status === 'draft' && can('payment.post')
      ? <Button size="sm" disabled={post.isPending} aria-label={`Post payment ${r.number}`} onClick={() => post.mutate(r.id)}>Post</Button> : null },
  ]

  return (
    <div className="space-y-6">
      <PageHeader title="Payments" description="Pay posted supplier invoices in full or in part. Posting writes the journal entry (payable against bank) and must be done by someone other than the person who entered the payment." actions={picker && <Field label="Company" className="w-60">{picker}</Field>} />
      {can('payment.write') && (
        <form onSubmit={submit} className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 sm:p-(--panel-pad)">
          <h2 className="text-base font-semibold">New payment</h2>
          {suppliers.length === 0 ? <p className="text-sm text-muted-foreground">No posted invoices are open.</p> : (
            <>
              <div className="grid gap-4 sm:grid-cols-3">
                <Field label="Supplier"><OptionSelect label="Supplier" className="w-full" value={supplierId} onChange={(v) => { setPickedSupplier(v); setAmounts({}) }} options={suppliers} /></Field>
                <Field label="Payment date" htmlFor="pay-date"><Input id="pay-date" type="date" required value={date} onChange={(e) => setDate(e.target.value)} /></Field>
                <Field label="Reference" htmlFor="pay-ref"><Input id="pay-ref" maxLength={100} value={reference} onChange={(e) => setReference(e.target.value)} /></Field>
              </div>
              {mine.map((i) => (
                <div key={i.id} className="grid grid-cols-1 items-center gap-3 sm:grid-cols-[minmax(0,1fr)_11rem_auto] sm:gap-4 border-t border-border/60 pt-4 text-sm">
                  <span className="flex flex-wrap items-center gap-x-2 gap-y-1"><CodeChip>{i.number}</CodeChip><span>{i.supplier_invoice_number}, due {i.due_date}, open {i.open} {i.currency}</span></span>
                  <Input aria-label={`Amount for ${i.number}`} placeholder="Amount" inputMode="decimal" pattern={AMOUNT} value={amounts[i.id] ?? ''} onChange={(e) => setAmounts((a) => ({ ...a, [i.id]: e.target.value }))} />
                  <Button type="button" variant="ghost" size="sm" onClick={() => setAmounts((a) => ({ ...a, [i.id]: i.open }))}>Pay in full</Button>
                </div>
              ))}
              <SettlementPreview kind="payment" companyId={companyId} date={date} allocations={allocations}
                foreign={mine.some((i) => allocations.some((a) => a.invoice_id === i.id) && i.currency !== i.base_currency)} />
              {create.error && <p role="alert" className="text-sm text-destructive">{create.error.message}</p>}
              <Button type="submit" disabled={create.isPending || allocations.length === 0}>Save draft payment</Button>
            </>
          )}
        </form>
      )}
      {post.error && <p role="alert" className="text-sm text-destructive">{post.error.message}</p>}
      <Section title="Payments">
        <DataGrid cards caption="Payments" columns={columns} rows={list.data?.items} getRowId={(r) => r.id} loading={list.isFetching} error={list.error} onRetry={() => list.refetch()}
          page={list.data && { offset, limit, total: list.data.total }} onPageChange={setOffset} onLimitChange={(l) => { setLimit(l); setOffset(0) }}
          empty={<EmptyState title="No payments" hint="Pay a posted invoice to see it here." />} />
      </Section>
    </div>
  )
}
