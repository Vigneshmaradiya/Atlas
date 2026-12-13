import { useState } from 'react'
import { ProductCell, EntityCell } from '@/components/cells'
import { Donut, LineChart } from '@/components/charts'
import { KpiTile } from '@/components/kpi'
import { ShineBorder } from '@/components/magicui/shine-border'
import { StatusPill } from '@/components/pills'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { cn } from '@/lib/utils'
import { KPIS, MOVES, ORDERS, PRODUCTION, SAMPLE_LABEL, STOCK, TRIAL } from './landing-sample'

const TABS = ['Home', 'Stock overview', 'Trial balance', 'Production orders'] as const
type Tab = (typeof TABS)[number]

/** The front-page preview: the real Atlas components fed with sample data, in one glass window. No network, no sign-in, follows light and dark. */
export default function LandingPreview() {
  const [tab, setTab] = useState<Tab>('Home')
  return (
    <div className="landing-preview relative rounded-panel bg-card/80 p-4 text-left text-foreground shadow-float ring-1 ring-border/70 backdrop-blur-xl sm:p-6">
      <ShineBorder borderWidth={1} duration={14} shineColor={['var(--ring)', 'var(--tile-ink)']} />
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div role="tablist" aria-label="Preview screens" className="inline-flex flex-wrap gap-1 rounded-pill bg-muted p-1 shadow-field">
          {TABS.map((t) => (
            <button key={t} role="tab" type="button" aria-selected={tab === t} aria-controls="preview-panel" onClick={() => setTab(t)}
              className={cn('h-9 rounded-pill px-4 text-sm font-semibold transition-colors', tab === t ? 'bg-primary text-primary-foreground shadow-soft' : 'text-muted-foreground hover:text-foreground')}>{t}</button>
          ))}
        </div>
        <StatusPill tone="info">{SAMPLE_LABEL}</StatusPill>
      </div>

      <div id="preview-panel" role="tabpanel" aria-label={tab} className="min-h-[26rem]">
        {tab === 'Home' && (
          <div className="space-y-4">
            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">{KPIS.map((k) => <KpiTile key={k.label} label={k.label} value={k.value} tone={k.tone} />)}</div>
            <div className="grid gap-4 lg:grid-cols-5">
              <div className="rounded-card bg-card p-5 shadow-soft ring-1 ring-border/60 lg:col-span-3">
                <p className="mb-2 text-sm font-semibold">Stock movements per day</p>
                <LineChart series={[{ label: 'Movements', values: MOVES.values, tone: 'success' }]} xLabels={MOVES.labels} caption="Sample stock movements per day" />
              </div>
              <div className="rounded-card bg-card p-5 shadow-soft ring-1 ring-border/60 lg:col-span-2">
                <p className="mb-2 text-sm font-semibold">Purchase orders by status</p>
                <Donut data={ORDERS} total={ORDERS.reduce((n, o) => n + o.value, 0)} caption="orders" />
              </div>
            </div>
          </div>
        )}

        {tab === 'Stock overview' && (
          <Table aria-label="Sample stock overview">
            <TableHeader><TableRow><TableHead>Product</TableHead><TableHead>Warehouse</TableHead><TableHead className="text-right">On hand</TableHead><TableHead className="text-right">Available</TableHead><TableHead>Status</TableHead></TableRow></TableHeader>
            <TableBody>
              {STOCK.map((r) => (
                <TableRow key={r.sku}>
                  <TableCell><ProductCell name={r.product} sku={r.sku} /></TableCell><TableCell>{r.warehouse}</TableCell>
                  <TableCell className="text-right tabular-nums">{r.onHand}</TableCell><TableCell className="text-right tabular-nums">{r.available}</TableCell>
                  <TableCell><StatusPill tone={r.tone}>{r.state}</StatusPill></TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}

        {tab === 'Trial balance' && (
          <Table aria-label="Sample trial balance">
            <TableHeader><TableRow><TableHead>Account</TableHead><TableHead className="text-right">Debit</TableHead><TableHead className="text-right">Credit</TableHead></TableRow></TableHeader>
            <TableBody>
              {TRIAL.map((r) => (
                <TableRow key={r.code}>
                  <TableCell><EntityCell codeFirst code={r.code} name={r.name} /></TableCell>
                  <TableCell className="text-right tabular-nums">{r.debit}</TableCell><TableCell className="text-right tabular-nums">{r.credit}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}

        {tab === 'Production orders' && (
          <Table aria-label="Sample production orders">
            <TableHeader><TableRow><TableHead>Number</TableHead><TableHead>Product</TableHead><TableHead className="text-right">Planned</TableHead><TableHead>Status</TableHead></TableRow></TableHeader>
            <TableBody>
              {PRODUCTION.map((r) => (
                <TableRow key={r.number}>
                  <TableCell className="tabular-nums">{r.number}</TableCell><TableCell><ProductCell name={r.product} sku={r.sku} /></TableCell>
                  <TableCell className="text-right tabular-nums">{r.qty}</TableCell><TableCell><StatusPill tone={r.tone}>{r.state}</StatusPill></TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </div>
    </div>
  )
}
