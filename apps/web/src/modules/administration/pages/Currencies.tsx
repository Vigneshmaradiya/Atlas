import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { CurrencySelect } from '@/components/currency-select'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormDialog } from '@/components/form'
import { EmptyState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useCurrencies } from '@/lib/currencies'
import { formatDateTime, formatRate } from '@/lib/format'
import { useMe } from '@/shell/me'
import { WhyLocked, GuidePanel } from '@/components/guide'
import { currencies as guide } from '@/help/organisation'

type Rate = components['schemas']['Rate']
type Company = components['schemas']['Company']

const today = () => new Date().toISOString().slice(0, 10)

const RATE_COLUMNS: GridColumn<Rate>[] = [
  { id: 'date', header: 'Rate date', kind: 'date', value: (r) => r.rate_date },
  { id: 'pair', header: 'Pair', kind: 'mono', value: (r) => `${r.from_currency}/${r.to_currency}` },
  { id: 'rate', header: 'Rate', kind: 'number', value: (r) => r.rate, render: (r) => <span className="tabular-nums">1 {r.from_currency} = {formatRate(r.rate)} {r.to_currency}</span> },
  { id: 'source', header: 'Source', value: (r) => (r.source === 'ecb' ? 'ECB daily reference rate' : 'Entered by hand') },
  { id: 'at', header: 'Stored', value: (r) => r.created_at, render: (r) => formatDateTime(r.created_at) },
]

/** One company's ledger (base) currency. It cannot change once entries exist in another currency (the server refuses with a reason). */
function BaseCurrency({ company, canWrite }: { company: Company; canWrite: boolean }) {
  const qc = useQueryClient()
  const [code, setCode] = useState(company.base_currency)
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/companies/{id}/base-currency', { params: { path: { id: company.id } }, body: { currency: code } })),
    onSuccess: async () => { toast.success(`${company.name} now keeps its books in ${code}`); await qc.invalidateQueries({ queryKey: ['companies'] }) },
  })
  return (
    <div className="flex flex-wrap items-end gap-3">
      <div className="min-w-48"><span className="text-sm font-medium">{company.name}</span></div>
      <div className="w-80"><CurrencySelect label={`Base currency of ${company.name}`} base={company.base_currency} value={code} onChange={setCode} disabled={!canWrite} /></div>
      {canWrite && <Button variant="outline" disabled={save.isPending || code === company.base_currency} onClick={() => save.mutate()}>Save</Button>}
      <WhyLocked className="basis-full">The base currency cannot be changed once entries exist in another currency. If you try, the server refuses and says why.</WhyLocked>
      {save.error && <p role="alert" className="basis-full text-sm text-destructive">{save.error.message}</p>}
    </div>
  )
}

function Converter({ companyId }: { companyId?: string }) {
  const [amount, setAmount] = useState('100')
  const [from, setFrom] = useState('EUR')
  const [to, setTo] = useState('USD')
  const [date, setDate] = useState('')
  const run = useMutation({
    mutationFn: () => ok(api.GET('/currencies/convert', { params: { query: { amount, from, to, date: date || undefined, company_id: companyId } } })),
  })
  const r = run.data
  return (
    <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); run.mutate() }}>
      <div className="flex flex-wrap items-end gap-3">
        <div className="space-y-1.5"><Label htmlFor="cv-amount">Amount</Label><Input id="cv-amount" className="w-36" required inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} /></div>
        <div className="w-72 space-y-1.5"><Label htmlFor="cv-from">From</Label><CurrencySelect id="cv-from" label="Convert from" value={from} onChange={setFrom} /></div>
        <div className="w-72 space-y-1.5"><Label htmlFor="cv-to">To</Label><CurrencySelect id="cv-to" label="Convert to" value={to} onChange={setTo} /></div>
        <div className="space-y-1.5"><Label htmlFor="cv-date">On or before</Label><Input id="cv-date" type="date" className="w-44" value={date} onChange={(e) => setDate(e.target.value)} /></div>
        <Button type="submit" disabled={run.isPending}>Convert</Button>
      </div>
      {run.error && <p role="alert" className="text-sm text-destructive">{run.error.message}</p>}
      {r && (
        <p aria-live="polite" data-testid="conversion-result" className="text-sm">
          <span className="text-lg font-semibold tabular-nums">{r.amount} {r.from_currency} = {r.converted} {r.to_currency}</span>
          <span className="block text-muted-foreground">At 1 {r.from_currency} = {formatRate(r.rate)} {r.to_currency}, the rate of {r.rate_date} ({r.path}). Daily reference rates, not live market prices.</span>
        </p>
      )}
    </form>
  )
}

export default function Currencies() {
  const qc = useQueryClient()
  const { can } = useMe()
  const canWrite = can('currency.write')
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [dateFrom, setDateFrom] = useState('')
  const [dateTo, setDateTo] = useState('')
  const [open, setOpen] = useState(false)
  const [form, setForm] = useState({ from: 'EUR', to: 'USD', rate: '', date: today() })
  const catalogue = useCurrencies()
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')) })
  const rates = useQuery({
    queryKey: ['currency-rates', from, to, dateFrom, dateTo],
    queryFn: () => ok(api.GET('/currencies/rates', { params: { query: { from_currency: from || undefined, to_currency: to || undefined, date_from: dateFrom || undefined, date_to: dateTo || undefined } } })),
  })
  const settings = useQuery({ queryKey: ['currency-settings'], queryFn: () => ok(api.GET('/currencies/settings')) })
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: ['currency-rates'] }), qc.invalidateQueries({ queryKey: ['currency-settings'] }), qc.invalidateQueries({ queryKey: ['rate'] })])
  const add = useMutation({
    mutationFn: () => ok(api.POST('/currencies/rates', { body: { from_currency: form.from, to_currency: form.to, rate: form.rate, rate_date: form.date } })),
    onSuccess: async () => { toast.success(`Rate ${form.from}/${form.to} saved`); setOpen(false); await refresh() },
  })
  const fetchNow = useMutation({
    mutationFn: () => ok(api.POST('/currencies/fetch')),
    onSuccess: async (o) => { if (o.status === 'ok') toast.success(o.message); else toast.error(o.message); await refresh() },
    onError: refresh,
  })
  const toggle = useMutation({
    mutationFn: (auto_update: boolean) => ok(api.PUT('/currencies/settings', { body: { auto_update } })),
    onSuccess: refresh,
  })
  const s = settings.data
  // The currencies this organisation actually uses: every base currency and every one that appears in a stored rate.
  const used = [...new Set([...(companies.data ?? []).map((c) => c.base_currency), ...(rates.data ?? []).flatMap((r) => [r.from_currency, r.to_currency])])].sort()
  const names = new Map((catalogue.data ?? []).map((c) => [c.code, c] as const))
  return (
    <div className="space-y-8">
      <PageHeader title="Currencies" description="The ISO 4217 list, each company's base currency, and the exchange rates used to turn foreign-currency documents into it. Rates are daily reference rates, updated on ECB working days; they are not real-time."
        actions={canWrite && <Button onClick={() => { add.reset(); setOpen(true) }}>Add a rate</Button>} />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => { add.reset(); setForm({ from: 'USD', to: 'EUR', rate: '0.9215', date: '2026-03-02' }); setOpen(true) } : undefined} />

      <Section title="Base currency" description="The currency a company keeps its books in. Foreign-currency invoices post to the ledger in it, from the rate frozen on the document.">
        <div className="space-y-3">{companies.data?.map((c) => <BaseCurrency key={`${c.id}:${c.base_currency}`} company={c} canWrite={canWrite} />)}</div>
      </Section>

      <Section title="Daily rates from the European Central Bank" description="Off by default: Atlas contacts nobody unless you switch this on or press Fetch now. Rates are published on ECB working days, against the euro; other pairs are worked out from them.">
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-3">
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" className="size-4" checked={!!s?.auto_update} disabled={!canWrite || !s || toggle.isPending} onChange={(e) => toggle.mutate(e.target.checked)} />
              Update the rates automatically each working day
            </label>
            {canWrite && <Button variant="outline" disabled={fetchNow.isPending} onClick={() => fetchNow.mutate()}>{fetchNow.isPending ? 'Fetching...' : 'Fetch now'}</Button>}
          </div>
          {s?.last_attempt_at
            ? <MessageStrip tone={s.last_status === 'ok' ? 'success' : 'warning'} title={`Last attempt ${formatDateTime(s.last_attempt_at)}: ${s.last_status === 'ok' ? 'succeeded' : 'failed'}`}>
              {s.last_message}{s.last_rate_date && s.last_status === 'ok' ? ` Rates dated ${s.last_rate_date}.` : ''}
            </MessageStrip>
            : <p className="text-sm text-muted-foreground">No fetch has been attempted yet.</p>}
          {toggle.error && <p role="alert" className="text-sm text-destructive">{toggle.error.message}</p>}
        </div>
      </Section>

      <Section title="Convert an amount" description="Uses the newest stored rate on or before the date. Amounts round to the target currency's own decimals (JPY 0, EUR 2, KWD 3).">
        <Converter companyId={companies.data?.[0]?.id} />
      </Section>

      <Section title="Currencies in use" description={`${catalogue.data?.length ?? '...'} currencies are available to choose from; these are the ones this organisation uses.`}>
        <p className="text-sm" data-testid="currencies-in-use">{used.length ? used.map((c) => `${c} ${names.get(c)?.name ?? ''}`.trim()).join(' · ') : 'None yet.'}</p>
      </Section>

      <Section title="Exchange rates" description="Stored rates are never changed. A newer rate for the same day and pair is added as a new row, and the newest one is used.">
        <div className="mb-3 flex flex-wrap items-end gap-3">
          <div className="w-64 space-y-1.5"><Label htmlFor="rf-from">From</Label><CurrencySelect id="rf-from" label="Filter from currency" value={from} onChange={setFrom} /></div>
          <div className="w-64 space-y-1.5"><Label htmlFor="rf-to">To</Label><CurrencySelect id="rf-to" label="Filter to currency" value={to} onChange={setTo} /></div>
          <div className="space-y-1.5"><Label htmlFor="rf-df">Dated from</Label><Input id="rf-df" type="date" className="w-44" value={dateFrom} onChange={(e) => setDateFrom(e.target.value)} /></div>
          <div className="space-y-1.5"><Label htmlFor="rf-dt">Dated to</Label><Input id="rf-dt" type="date" className="w-44" value={dateTo} onChange={(e) => setDateTo(e.target.value)} /></div>
          {(from || to || dateFrom || dateTo) && <Button variant="ghost" onClick={() => { setFrom(''); setTo(''); setDateFrom(''); setDateTo('') }}>Clear filters</Button>}
        </div>
        <DataGrid caption="Exchange rates" columns={RATE_COLUMNS} rows={rates.data} getRowId={(r) => r.id} loading={rates.isFetching} error={rates.error} onRetry={() => rates.refetch()}
          empty={<EmptyState title="No rates yet" hint={canWrite ? 'Add one by hand, or turn on the daily ECB fetch.' : undefined} />} />
      </Section>

      <FormDialog title="Add an exchange rate" description="1 unit of the first currency is worth this many units of the second, on the date given. Daily rates, not intraday." open={open} onOpenChange={setOpen}
        onSubmit={() => add.mutate()} pending={add.isPending} error={add.error} submitLabel="Save rate">
        <Field label="From currency" htmlFor="ar-from"><CurrencySelect id="ar-from" label="From currency" value={form.from} onChange={(c) => setForm({ ...form, from: c })} /></Field>
        <Field label="To currency" htmlFor="ar-to"><CurrencySelect id="ar-to" label="To currency" value={form.to} onChange={(c) => setForm({ ...form, to: c })} /></Field>
        <Field label="Rate" htmlFor="ar-rate" hint="For example 1.0842. At most 10 decimal places."><Input id="ar-rate" required inputMode="decimal" value={form.rate} onChange={(e) => setForm({ ...form, rate: e.target.value })} /></Field>
        <Field label="Rate date" htmlFor="ar-date"><Input id="ar-date" type="date" required value={form.date} onChange={(e) => setForm({ ...form, date: e.target.value })} /></Field>
      </FormDialog>
    </div>
  )
}
