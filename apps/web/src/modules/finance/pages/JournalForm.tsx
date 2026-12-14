import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Link, useNavigate } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { OptionSelect } from '@/components/controls'
import { PageHeader } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { Field } from '@/components/form'
import { useCompany } from '../CompanyPicker'
import { CurrencySelect } from '@/components/currency-select'
import { useBaseCurrency } from '@/lib/currencies'

type Row = { account_id: string; debit: string; credit: string; cost_centre_id: string }
const blankRow: Row = { account_id: '', debit: '', credit: '', cost_centre_id: '' }
const AMOUNT = '[0-9]+(\\.[0-9]{1,4})?'
const cents = (s: string) => Math.round(Number(s || 0) * 10000)

/** Writes a draft journal entry. It is posted afterwards, by someone else, from the entry's page. */
export default function JournalForm() {
  const navigate = useNavigate()
  const qc = useQueryClient()
  const { companyId, picker } = useCompany()
  const accounts = useQuery({
    queryKey: ['accounts', companyId], enabled: !!companyId,
    queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })),
  })
  const { can } = useMe()
  const centres = useQuery({
    queryKey: ['cost-centres', companyId], enabled: !!companyId && can('cost_centre.read'),
    queryFn: () => ok(api.GET('/cost-centres', { params: { query: { company_id: companyId } } })),
  })
  const centreOptions = [{ value: '', label: 'No cost centre' }, ...(centres.data ?? []).filter((c) => c.active).map((c) => ({ value: c.id, label: `${c.code} ${c.name}` }))]
  const [date, setDate] = useState(() => new Date().toISOString().slice(0, 10))
  const [currency, setCurrency] = useState('')
  const base = useBaseCurrency(companyId)
  const [memo, setMemo] = useState('')
  const [rows, setRows] = useState<Row[]>([blankRow, blankRow])
  const options = (accounts.data ?? []).filter((a) => a.postable && a.active).map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))
  const debits = rows.reduce((n, r) => n + cents(r.debit), 0)
  const credits = rows.reduce((n, r) => n + cents(r.credit), 0)
  const balanced = debits === credits && debits > 0
  const setRow = (i: number, patch: Partial<Row>) => setRows((rs) => rs.map((r, j) => (j === i ? { ...r, ...patch } : r)))

  const save = useMutation({
    mutationFn: () => ok(api.POST('/journal-entries', { body: {
      company_id: companyId, entry_date: date, currency: currency || base || '', memo: memo || null,
      lines: rows.map((r) => ({ account_id: r.account_id || options[0]?.value || '', debit: r.debit || '0', credit: r.credit || '0', cost_centre_id: r.cost_centre_id || null })),
    } })),
    onSuccess: async (e) => { await qc.invalidateQueries({ queryKey: ['journal-entries'] }); navigate(`/journal-entries/${e.header.id}`) },
  })
  const submit = (e: FormEvent) => { e.preventDefault(); save.mutate() }

  return (
    <form onSubmit={submit} className="space-y-6 pb-24">
      <PageHeader title="New journal entry" description="Saved as a draft. Debits must equal credits. Someone other than you posts it." actions={picker && <Field label="Company" className="w-60">{picker}</Field>} />
      <section aria-labelledby="je-details" className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <h2 id="je-details" className="text-base font-semibold">Details</h2>
        <div className="grid gap-4 sm:grid-cols-3">
          <div className="space-y-1.5"><Label htmlFor="je-date">Date</Label><Input id="je-date" type="date" required value={date} onChange={(e) => setDate(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="je-cur">Currency</Label><CurrencySelect id="je-cur" label="Currency" base={base} value={currency || base || ''} onChange={setCurrency} /></div>
          <div className="space-y-1.5"><Label htmlFor="je-memo">Memo</Label><Input id="je-memo" maxLength={200} value={memo} onChange={(e) => setMemo(e.target.value)} /></div>
        </div>
      </section>
      <section aria-labelledby="je-lines" className="space-y-3 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4">
        <div className="flex items-center justify-between gap-3">
          <h2 id="je-lines" className="text-base font-semibold">Lines</h2>
          <Button type="button" variant="outline" size="sm" onClick={() => setRows((rs) => [...rs, blankRow])}><Plus className="size-4" aria-hidden />Add line</Button>
        </div>
        {accounts.isSuccess && options.length === 0 && (
          <p role="status" className="rounded-dense bg-muted px-4 py-3 text-sm">
            This company has no accounts to post to yet. <Link to="/accounts" className="font-semibold underline underline-offset-2">Add the starter chart or create accounts</Link>, then come back.
          </p>
        )}
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-2 items-center gap-3 rounded-dense border bg-background p-3 lg:grid-cols-[2rem_minmax(0,1fr)_14rem_9rem_9rem_2.25rem] lg:border-0 lg:bg-transparent lg:p-0">
            <span className="hidden text-sm tabular-nums text-muted-foreground lg:block">{i + 1}</span>
            <div className="col-span-2 lg:col-span-1">
              <OptionSelect label={`Account ${i + 1}`} className="w-full" value={r.account_id || options[0]?.value || ''} onChange={(v) => setRow(i, { account_id: v })} options={options} />
            </div>
            <OptionSelect label={`Cost centre ${i + 1}`} className="w-full" value={r.cost_centre_id} onChange={(v) => setRow(i, { cost_centre_id: v })} options={centreOptions} />
            <Input aria-label={`Debit ${i + 1}`} placeholder="Debit" inputMode="decimal" pattern={AMOUNT} value={r.debit} onChange={(e) => setRow(i, { debit: e.target.value, credit: e.target.value ? '' : r.credit })} />
            <Input aria-label={`Credit ${i + 1}`} placeholder="Credit" inputMode="decimal" pattern={AMOUNT} value={r.credit} onChange={(e) => setRow(i, { credit: e.target.value, debit: e.target.value ? '' : r.debit })} />
            <Button type="button" variant="ghost" size="icon" aria-label={`Remove line ${i + 1}`} disabled={rows.length <= 2} onClick={() => setRows((rs) => rs.filter((_, j) => j !== i))}><Trash2 className="size-4" aria-hidden /></Button>
          </div>
        ))}
        <p role="status" className={`text-sm ${balanced ? 'text-success' : 'text-muted-foreground'}`}>
          Debits {(debits / 10000).toFixed(2)}, credits {(credits / 10000).toFixed(2)}. {balanced ? 'Balanced.' : 'Not balanced yet.'}
        </p>
      </section>
      {save.error && <p role="alert" className="text-sm text-destructive">{save.error.message}</p>}
      <div className="sticky bottom-0 -mx-1 flex items-center justify-end gap-2 border-t bg-background/95 px-1 py-3 backdrop-blur">
        <Button type="button" variant="outline" render={<Link to="/journal-entries" />}>Cancel</Button>
        <Button type="submit" disabled={save.isPending || !balanced || !companyId || options.length === 0}>Save draft</Button>
      </div>
    </form>
  )
}
