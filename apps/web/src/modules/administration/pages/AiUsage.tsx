import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Link } from 'react-router'
import { toast } from 'sonner'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { BarList, LineChart } from '@/components/charts'
import { OptionSelect } from '@/components/controls'
import { KpiTile } from '@/components/kpi'
import { ErrorState, MessageStrip, PageHeader, TableSkeleton } from '@/components/page'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'

type Row = components['schemas']['UsageRow']
type Price = components['schemas']['ModelPrice']

const n0 = (v: number) => v.toLocaleString('en-IN')
const compact = (v: number) => new Intl.NumberFormat('en-IN', { notation: 'compact', maximumFractionDigits: 1 }).format(v)
const money = (v: string | number | null | undefined) => (v == null ? '-' : Number(v).toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 4 }))
const tokens = (r: Row) => r.input_tokens + r.output_tokens
const ALL = 'all'
/** The database keeps four decimals (2.5000); people type 2.5. */
const plain = (v?: string) => (v?.includes('.') ? v.replace(/0+$/, '').replace(/\.$/, '') : v) ?? ''

/** Every day of the period, with zeros where nothing happened, so the line shows gaps as gaps. */
function series(days: number, rows: Row[], pick: (r: Row) => number) {
  const by = new Map(rows.map((r) => [r.key, pick(r)]))
  const out: { label: string; value: number }[] = []
  const end = new Date()
  for (let i = Math.min(days, 90) - 1; i >= 0; i--) {
    const d = new Date(end); d.setDate(end.getDate() - i)
    const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
    out.push({ label: key, value: by.get(key) ?? 0 })
  }
  return out
}

function PriceEditor({ model, price }: { model: string; price?: Price }) {
  const qc = useQueryClient()
  const [pin, setPin] = useState(plain(price?.price_input_per_m))
  const [pout, setPout] = useState(plain(price?.price_output_per_m))
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/ai/model-prices', { body: { model, price_input_per_m: pin.trim() || null, price_output_per_m: pout.trim() || null } })),
    onSuccess: () => { toast.success(pin.trim() ? `Price saved for ${model}` : `Price removed for ${model}`); void qc.invalidateQueries({ queryKey: ['ai-usage'] }); void qc.invalidateQueries({ queryKey: ['ai-model-prices'] }) },
    onError: (e) => toast.error(e.message),
  })
  const dirty = pin !== plain(price?.price_input_per_m) || pout !== plain(price?.price_output_per_m)
  return (
    <form className="flex items-center justify-end gap-2" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
      <Input aria-label={`Input price per million tokens for ${model}`} inputMode="decimal" className="h-8 w-24 text-right" placeholder="in" value={pin} onChange={(e) => setPin(e.target.value)} />
      <Input aria-label={`Output price per million tokens for ${model}`} inputMode="decimal" className="h-8 w-24 text-right" placeholder="out" value={pout} onChange={(e) => setPout(e.target.value)} />
      <Button type="submit" size="sm" variant="outline" disabled={!dirty || save.isPending}>Save</Button>
    </form>
  )
}

export default function AiUsage() {
  const [days, setDays] = useState(30)
  const [person, setPerson] = useState(ALL)
  const [model, setModel] = useState(ALL)
  const [metric, setMetric] = useState<'tokens' | 'cost'>('tokens')
  const query = (p: string, m: string) => ({ days, ...(p !== ALL ? { person: p } : {}), ...(m !== ALL ? { model: m } : {}) })
  const everyone = useQuery({ queryKey: ['ai-usage', days, ALL, ALL], queryFn: () => ok(api.GET('/ai/usage', { params: { query: query(ALL, ALL) } })) })
  const narrowed = person !== ALL || model !== ALL
  const filtered = useQuery({ queryKey: ['ai-usage', days, person, model], queryFn: () => ok(api.GET('/ai/usage', { params: { query: query(person, model) } })), enabled: narrowed })
  const prices = useQuery({ queryKey: ['ai-model-prices'], queryFn: () => ok(api.GET('/ai/model-prices')) })
  const q = narrowed ? filtered : everyone
  const d = q.data
  const priceOf = useMemo(() => new Map((prices.data ?? []).map((p) => [p.model, p])), [prices.data])
  const priced = !!d && d.totals.cost != null
  const questions = d?.requests ?? 0
  const perQuestion = d && questions > 0 ? tokens(d.totals) / (narrowed ? Math.max(1, d.totals.calls) : questions) : 0

  return (
    <div className="space-y-6">
      <PageHeader title="AI usage and cost" description="What the AI assistant used: questions, tokens and an estimated cost, by day, person, model and connection."
        actions={<Button variant="outline" nativeButton={false} render={<Link to="/ai" />}>AI settings</Button>} />
      <div className="flex flex-wrap items-center gap-3">
        <OptionSelect label="Period" value={String(days)} onChange={(v) => setDays(Number(v))} options={[{ value: '7', label: 'Last 7 days' }, { value: '30', label: 'Last 30 days' }, { value: '90', label: 'Last 90 days' }, { value: '365', label: 'Last year' }]} />
        <OptionSelect label="Person" value={person} onChange={setPerson} options={[{ value: ALL, label: 'Everyone' }, ...(everyone.data?.by_person ?? []).filter((r) => r.key).map((r) => ({ value: r.key, label: r.label }))]} />
        <OptionSelect label="Model" value={model} onChange={setModel} options={[{ value: ALL, label: 'All models' }, ...(everyone.data?.by_model ?? []).map((r) => ({ value: r.key, label: r.label }))]} />
        {narrowed && <Button variant="ghost" size="sm" onClick={() => { setPerson(ALL); setModel(ALL) }}>Clear filters</Button>}
      </div>
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {q.isPending && <TableSkeleton rows={4} cols={4} />}
      {d && d.totals.calls === 0 && (
        <MessageStrip tone="info">{narrowed ? 'No AI use matches these filters in this period.' : 'No AI use in this period yet. Tokens are counted from each question on; ask Atlas something and come back.'}</MessageStrip>
      )}
      {d && d.totals.calls > 0 && (
        <>
          <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
            <KpiTile label="Estimated cost" tone="yellow" value={priced ? money(d.totals.cost) : 'No prices yet'}>
              <p className="text-sm text-(--tile-ink)">{priced ? (d.totals.unpriced_calls > 0 ? `${n0(d.totals.unpriced_calls)} calls have no price and are left out.` : 'In the currency of the prices you entered.') : 'Enter a price per model below.'}</p>
            </KpiTile>
            <KpiTile label={narrowed ? 'Questions (all people)' : 'Questions'} value={n0(questions)}><p className="text-sm text-muted-foreground">{n0(d.totals.calls)} model calls</p></KpiTile>
            <KpiTile label="Tokens" value={compact(tokens(d.totals))}><p className="text-sm text-muted-foreground">{n0(d.totals.input_tokens)} in, {n0(d.totals.output_tokens)} out</p></KpiTile>
            <KpiTile label="Tokens per question" value={compact(perQuestion)}><p className="text-sm text-muted-foreground">{priced && questions > 0 && !narrowed ? `about ${money(Number(d.totals.cost) / questions)} each` : 'average over the period'}</p></KpiTile>
          </div>

          <section className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 className="text-base font-semibold">{metric === 'tokens' ? 'Tokens per day' : 'Estimated cost per day'}</h2>
              <div role="group" aria-label="Chart shows" className="flex gap-1">
                <Button size="sm" variant={metric === 'tokens' ? 'default' : 'outline'} aria-pressed={metric === 'tokens'} onClick={() => setMetric('tokens')}>Tokens</Button>
                <Button size="sm" variant={metric === 'cost' ? 'default' : 'outline'} aria-pressed={metric === 'cost'} disabled={!priced} onClick={() => setMetric('cost')}>Cost</Button>
              </div>
            </div>
            {(() => {
              const s = series(days, d.by_day, metric === 'tokens' ? tokens : (r) => Number(r.cost ?? 0))
              return <LineChart series={[{ label: metric === 'tokens' ? 'Tokens' : 'Cost', values: s.map((p) => p.value), tone: 'primary' }]} xLabels={s.map((p) => p.label.slice(5))} caption={`${metric === 'tokens' ? 'Tokens' : 'Estimated cost'} per day, last ${Math.min(days, 90)} days`} format={(v) => (metric === 'tokens' ? compact(v) : money(v))} />
            })()}
            {days > 90 && <p className="text-xs text-muted-foreground">The chart shows the last 90 days; the totals above cover the whole period.</p>}
          </section>

          <div className="grid gap-4 lg:grid-cols-2">
            <section className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
              <h2 className="text-base font-semibold">{priced ? 'Cost by person' : 'Tokens by person'}</h2>
              <BarList data={d.by_person.map((r) => ({ label: r.label, value: priced ? Number(r.cost ?? 0) : tokens(r) }))} format={priced ? money : compact} />
            </section>
            <section className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
              <h2 className="text-base font-semibold">{priced ? 'Cost by model' : 'Tokens by model'}</h2>
              <BarList data={d.by_model.map((r) => ({ label: r.label, value: priced ? Number(r.cost ?? 0) : tokens(r), tone: 'success' as const }))} format={priced ? money : compact} />
            </section>
          </div>
        </>
      )}

      {everyone.data && everyone.data.by_model.length > 0 && (
        <section id="ai-prices" className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
          <div>
            <h2 className="text-base font-semibold">Models and prices</h2>
            <p className="text-sm text-muted-foreground">Providers do not report prices, so enter what your provider charges per million tokens (input, output) for each model, in your own currency. Costs are estimates; the provider's bill is the truth.</p>
          </div>
          <Table>
            <TableHeader><TableRow>
              <TableHead>Model</TableHead><TableHead className="text-right">Calls</TableHead><TableHead className="text-right">Input tokens</TableHead><TableHead className="text-right">Output tokens</TableHead>
              <TableHead className="text-right">Estimated cost</TableHead><TableHead className="text-right">Price per million (in / out)</TableHead>
            </TableRow></TableHeader>
            <TableBody>
              {everyone.data.by_model.map((r) => (
                <TableRow key={r.key}>
                  <TableCell>{r.label} {r.unpriced_calls > 0 && <Badge variant="outline">no price</Badge>}</TableCell>
                  <TableCell className="text-right tabular-nums">{n0(r.calls)}</TableCell>
                  <TableCell className="text-right tabular-nums">{n0(r.input_tokens)}</TableCell>
                  <TableCell className="text-right tabular-nums">{n0(r.output_tokens)}</TableCell>
                  <TableCell className="text-right tabular-nums">{money(r.cost)}</TableCell>
                  <TableCell><PriceEditor key={`${r.key}${priceOf.get(r.key)?.price_input_per_m}${priceOf.get(r.key)?.price_output_per_m}`} model={r.key} price={priceOf.get(r.key)} /></TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </section>
      )}

      {everyone.data && everyone.data.by_connection.length > 0 && (
        <section className="space-y-3 rounded-card bg-card p-5 shadow-soft ring-1 ring-border/70">
          <div>
            <h2 className="text-base font-semibold">Connections</h2>
            <p className="text-sm text-muted-foreground">Each call is recorded with the connection name you gave it in AI settings (or the provider), so a change of key or provider shows up here as a separate line.</p>
          </div>
          <Table>
            <TableHeader><TableRow>
              <TableHead>Connection</TableHead><TableHead className="text-right">Calls</TableHead><TableHead className="text-right">Input tokens</TableHead><TableHead className="text-right">Output tokens</TableHead><TableHead className="text-right">Estimated cost</TableHead>
            </TableRow></TableHeader>
            <TableBody>
              {everyone.data.by_connection.map((r) => (
                <TableRow key={r.key}>
                  <TableCell>{r.label}</TableCell><TableCell className="text-right tabular-nums">{n0(r.calls)}</TableCell>
                  <TableCell className="text-right tabular-nums">{n0(r.input_tokens)}</TableCell><TableCell className="text-right tabular-nums">{n0(r.output_tokens)}</TableCell>
                  <TableCell className="text-right tabular-nums">{money(r.cost)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </section>
      )}
    </div>
  )
}
