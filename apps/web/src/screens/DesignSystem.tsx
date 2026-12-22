import { Plus, Search, Trash2 } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Donut, LineChart, Sparkline, BarList } from '@/components/charts'
import { CodeChip, EntityCell, ProductCell } from '@/components/cells'
import { DateField, OptionSelect, SearchField } from '@/components/controls'
import { CurrencySelect } from '@/components/currency-select'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { FilterBar, FilterField } from '@/components/filter-bar'
import { Field, FormDialog, FormGrid } from '@/components/form'
import { KpiTile } from '@/components/kpi'
import { EmptyState, MessageStrip, StatusBadge } from '@/components/page'
import { Avatar, AvatarGroup, Chip, StatusPill } from '@/components/pills'
import { StatusTabs } from '@/components/status-tabs'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle, Panel } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Textarea } from '@/components/ui/textarea'
import { crumbsFor } from '@/shell/crumbs'

type Row = { no: string; supplier: string; date: string; status: string; total: string }
const ROWS: Row[] = [
  { no: 'PO-000104', supplier: 'Northwind Fasteners', date: '2026-12-01', status: 'draft', total: '1250.00' },
  { no: 'PO-000103', supplier: 'Harbor Steel', date: '2026-11-28', status: 'approved', total: '48200.00' },
  { no: 'PO-000102', supplier: 'Harbor Steel', date: '2026-11-21', status: 'partially_received', total: '9300.50' },
]
const COLUMNS: GridColumn<Row>[] = [
  { id: 'no', header: 'Number', value: (r) => r.no, kind: 'mono', sortable: true },
  { id: 'supplier', header: 'Supplier', value: (r) => r.supplier, sortable: true },
  { id: 'date', header: 'Date', value: (r) => r.date, kind: 'date', sortable: true },
  { id: 'status', header: 'Status', value: (r) => r.status, render: (r) => <StatusBadge status={r.status} /> },
  { id: 'total', header: 'Total', value: (r) => r.total, kind: 'money', currency: () => 'INR', sortable: true },
]

const TOKENS = ['background', 'card', 'primary', 'secondary', 'muted', 'accent', 'border', 'ring', 'chart-1', 'chart-5', 'success', 'success-soft', 'warning', 'warning-soft', 'info', 'info-soft', 'destructive', 'destructive-soft']

function Block({ title, rule, children }: { title: string; rule: string; children: ReactNode }) {
  return (
    <section className="space-y-3">
      <div><h3 className="text-base font-semibold tracking-tight">{title}</h3><p className="text-sm text-muted-foreground">{rule}</p></div>
      {children}
    </section>
  )
}

/** Every component and state, once. Rendered twice (light and dark) side by side so one look shows both themes. */
function Specimen() {
  const [tab, setTab] = useState('all')
  const [open, setOpen] = useState(false)
  const [val, setVal] = useState('a')
  return (
    <div className="space-y-8">
      <Block title="Colour" rule="Semantic names, light and dark in pairs. Text on a tint is the strong tone of the same family (AA).">
        <ul className="grid grid-cols-4 gap-2 sm:grid-cols-8">
          {TOKENS.map((t) => <li key={t} className="space-y-1 text-[0.6875rem] text-muted-foreground"><span className="block h-10 rounded-dense ring-1 ring-border" style={{ background: `var(--${t})` }} />{t}</li>)}
        </ul>
        <div className="flex flex-wrap gap-3">
          {['yellow', 'pink', 'blue'].map((t) => <span key={t} className="rounded-pill px-4 py-2 text-xs font-semibold text-(--tile-ink)" style={{ background: `var(--tile-${t})` }}>gradient tile {t}</span>)}
        </div>
      </Block>

      <Block title="Type and radius" rule="Manrope. 12 caption, 14 body, 16 lead, 20 section, 36 page title, 44 numeral. Radius: panel 24, card 16, control pill, dense 12. Headings are light (400) and tightly tracked; one orange accent (chart-1) per chart.">
        <div className="flex flex-wrap items-end gap-6">
          <p className="font-display text-4xl leading-none font-normal tracking-[-0.02em]">Page title 36</p>
          <p className="text-xl font-semibold">Section 20</p>
          <p className="text-sm">Body 14 <span className="tabular-nums">1,234,567.89</span></p>
          <p className="text-xs text-muted-foreground">Caption 12</p>
        </div>
        <div className="flex flex-wrap gap-4 text-xs text-muted-foreground">
          <span className="grid h-16 w-24 place-items-center rounded-panel bg-card ring-1 ring-border">24 panel</span>
          <span className="grid h-16 w-24 place-items-center rounded-card bg-card ring-1 ring-border">16 card</span>
          <span className="grid h-16 w-24 place-items-center rounded-pill bg-card ring-1 ring-border">pill</span>
          <span className="grid h-16 w-24 place-items-center rounded-dense bg-card ring-1 ring-border">12 dense</span>
        </div>
      </Block>

      <Block title="Buttons" rule="One pair: the near-black primary pill and the white secondary pill. Icon buttons are circles and carry a name. One primary per screen.">
        <div className="flex flex-wrap items-center gap-3">
          <Button>Primary</Button><Button variant="outline">Secondary</Button><Button variant="ghost">Ghost</Button>
          <Button variant="destructive">Delete</Button><Button disabled>Disabled</Button>
          <Button variant="secondary" size="icon" aria-label="Search"><Search className="size-4" aria-hidden /></Button>
          <Button variant="secondary" size="icon-sm" aria-label="Remove"><Trash2 className="size-4" aria-hidden /></Button>
          <Button variant="outline" size="sm">Small 36px</Button>
        </div>
      </Block>

      <Block title="Fields" rule="Label above (small, muted), control 44px, hint or error below. Pill fields with a soft inner shadow. One layout for every control.">
        <FormGrid>
          <Field label="Supplier"><OptionSelect label="Supplier" value={val} onChange={setVal} className="w-full" options={[{ value: 'a', label: 'Northwind Fasteners' }, { value: 'b', label: 'Harbor Steel' }]} /></Field>
          <Field label="Order date" hint="Defaults to today"><DateField value="2026-12-07" onChange={() => {}} /></Field>
          <Field label="Reference"><Input placeholder="Your own number" /></Field>
          <Field label="Currency" hint="Searchable, from the ISO 4217 list"><CurrencySelect label="Currency" value="INR" onChange={() => {}} /></Field>
          <Field label="Invalid example"><Input aria-invalid defaultValue="abc" /></Field>
          <Field label="Disabled"><Input disabled defaultValue="Locked" /></Field>
          <div className="sm:col-span-2"><Field label="Notes"><Textarea rows={2} /></Field></div>
        </FormGrid>
        <div className="flex flex-wrap items-center gap-6 text-sm">
          <label className="flex items-center gap-2"><Checkbox defaultChecked />Checked</label>
          <label className="flex items-center gap-2"><Checkbox />Unchecked</label>
          <label className="flex items-center gap-3"><Switch defaultChecked />Switch on</label>
          <label className="flex items-center gap-3"><Switch />Switch off</label>
        </div>
      </Block>

      <Block title="Filter bar" rule="Every filter is a labelled field of the same height on one baseline; Apply and Reset trail on the right. A filter without a label cannot be written.">
        <FilterBar label="Example filters" actions={<><Button variant="secondary">Reset</Button><Button>Apply</Button></>}>
          <FilterField label="Search" width="w-64"><SearchField label="Search example" value="" onSearch={() => {}} className="w-full" placeholder="Number or supplier" /></FilterField>
          <FilterField label="Status" width="w-48"><OptionSelect label="Status" value="all" onChange={() => {}} options={[{ value: 'all', label: 'All statuses' }]} /></FilterField>
          <FilterField label="From" width="w-44"><DateField value="" onChange={() => {}} /></FilterField>
          <FilterField label="To" width="w-44"><DateField value="" onChange={() => {}} /></FilterField>
        </FilterBar>
      </Block>

      <Block title="Cards, tiles and pills" rule="A key figure is a white card with a big numeral and lighter decimals. One gradient tile per page, for the hero number. Trend badges are green or red with the word, never colour alone.">
        <div className="grid gap-4 sm:grid-cols-3">
          <KpiTile label="Overdue sales invoices" value="93,422.50" unit="$" trend={{ value: '+36%', direction: 'up', note: 'vs last week' }} />
          <KpiTile label="Awaiting approval" value="12" tone="yellow" to="/approvals" />
          <KpiTile label="Overdue purchase invoices" value="170,024" unit="$" trend={{ value: '-8%', direction: 'down' }} />
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <StatusPill tone="success">Posted</StatusPill><StatusPill tone="warning">Open</StatusPill><StatusPill tone="info">Approved</StatusPill><StatusPill tone="destructive">Rejected</StatusPill><StatusPill>Draft</StatusPill>
          <Chip count={24}>Open</Chip><Chip onRemove={() => {}} removeLabel="Remove filter">Warehouse: Main</Chip>
          <Avatar name="Alice Admin" /><AvatarGroup names={['Alice Admin', 'Bob Buyer', 'Carol Clerk', 'Dana Dev', 'Eve Ops']} />
        </div>
        <Card><CardHeader><CardTitle>A card</CardTitle></CardHeader><CardContent className="text-muted-foreground">White, 16px radius, a soft shadow. Sits in a Panel or on the ground.</CardContent></Card>
      </Block>

      <Block title="Name and code" rule="A name with its code as a small chip, never a run-on grey mono string. The name truncates with the full text on hover; the chip never wraps.">
        <div className="flex flex-wrap items-center gap-6">
          <ProductCell name="M8 hex nut, zinc plated" sku="NUT-M8" /><ProductCell name="Harbor Steel" sku="HS-01" avatar /><EntityCell codeFirst code="4010" name="Sales revenue" />
          <span className="text-sm">Posted <CodeChip>PO-000104</CodeChip></span>
          <div className="w-40"><ProductCell name="A very long product name that has to truncate" sku="LONG-1" /></div>
        </div>
      </Block>

      <Block title="Tabs" rule="Pill tabs: the active one is the black pill. Status tabs carry counts.">
        <Tabs defaultValue="a"><TabsList><TabsTrigger value="a">Overview</TabsTrigger><TabsTrigger value="b">Items</TabsTrigger><TabsTrigger value="c">History</TabsTrigger></TabsList><TabsContent value="a" className="pt-2 text-muted-foreground">Overview panel.</TabsContent><TabsContent value="b" className="pt-2 text-muted-foreground">Items panel.</TabsContent><TabsContent value="c" className="pt-2 text-muted-foreground">History panel.</TabsContent></Tabs>
        <div className="rounded-card bg-card shadow-soft"><StatusTabs label="Example status" value={tab} onChange={setTab} tabs={[{ value: 'all', label: 'All', count: 3000 }, { value: 'draft', label: 'Draft', count: 750 }, { value: 'approved', label: 'Approved', count: 750 }]} /><div className="h-4" /></div>
      </Block>

      <Block title="List" rule="Title with a count chip, a soft header pill aligned with its columns, 56px rows, a hover row, status pills, pagination as pills.">
        <DataGrid caption="Example orders" columns={COLUMNS} rows={ROWS} getRowId={(r) => r.no} title="Purchase orders" page={{ offset: 0, limit: 25, total: 3 }} onLimitChange={() => {}} onPageChange={() => {}} exportAll={async () => ({ rows: ROWS })} />
      </Block>

      <Block title="Charts" rule="Thin lines with dot markers, a dashed grid and a value chip on hover or with the arrow keys; every chart has a text reading.">
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <Card><CardContent><LineChart caption="Invoices, last week against this week" xLabels={['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']} series={[{ label: 'Last week', values: [40, 62, 35, 48, 90, 70, 55], tone: 'ink' }, { label: 'This week', values: [52, 48, 80, 66, 120, 95, 110], tone: 'success' }]} /></CardContent></Card>
          <Card><CardContent><Donut caption="orders" total={26} data={[{ label: 'Approved', value: 12, tone: 'primary' }, { label: 'Received', value: 9, tone: 'success' }, { label: 'Draft', value: 5, tone: 'muted' }]} /></CardContent></Card>
          <Card><CardContent><BarList data={[{ label: 'Main warehouse', value: 120 }, { label: 'North depot', value: 64, tone: 'success' }]} /></CardContent></Card>
          <Card><CardContent><Sparkline caption="Movements per day" values={[2, 5, 3, 8, 6, 9, 12]} labels={['12-01', '12-07']} /></CardContent></Card>
        </div>
      </Block>

      <Block title="Messages, empty and dialog" rule="A strip sits above the content it concerns. A floating rounded modal: a round close button, Cancel as the white pill and the primary as the black pill, right-aligned.">
        <div className="space-y-2">
          <MessageStrip tone="info">Information: what is true right now.</MessageStrip>
          <MessageStrip tone="success">Success: the policy was saved.</MessageStrip>
          <MessageStrip tone="warning" title="Needs attention">Warning: three orders are over their approval limit.</MessageStrip>
          <MessageStrip tone="error">Error: the order could not be saved. Check the quantity on line 2.</MessageStrip>
        </div>
        <EmptyState title="No orders yet" hint="Orders appear here once someone creates one." action={<Button variant="outline">Add the first order</Button>} />
        <Button onClick={() => setOpen(true)}><Plus className="size-4" aria-hidden />Open a dialog</Button>
        <FormDialog title="Add a supplier" description="Suppliers are who you buy from." open={open} onOpenChange={setOpen} onSubmit={() => setOpen(false)} submitLabel="Save">
          <Field label="Name"><Input required /></Field>
          <Field label="Email" hint="Used for purchase orders"><Input type="email" /></Field>
        </FormDialog>
      </Block>

      <Block title="Breadcrumbs" rule="Built from the module manifests and page labels, never from raw address segments.">
        <p className="text-sm text-muted-foreground">/stock-ledger: {crumbsFor('/stock-ledger').map((c) => c.label).join(' / ')} &nbsp; /purchase-orders/new: {crumbsFor('/purchase-orders/new').map((c) => c.label).join(' / ')}</p>
      </Block>
    </div>
  )
}

/** The rules every screen is built from, shown with the real components, in light and dark side by side. Reached by address only (/design): it is not in the menu. */
export default function DesignSystem() {
  return (
    <div className="space-y-6">
      <header className="space-y-1.5">
        <h1 className="text-2xl font-semibold tracking-tight sm:text-[2rem]">Design system</h1>
        <p className="max-w-3xl text-sm text-muted-foreground">One visual language for every Atlas screen (ADR 0058). Everything below is the real component, not a picture of it. Light on the left, dark on the right.</p>
      </header>
      <div className="grid grid-cols-1 gap-6 2xl:grid-cols-2">
        {(['light', 'dark'] as const).map((theme) => (
          <Panel key={theme} data-theme={theme} aria-label={`${theme} theme`} className="bg-background text-foreground ring-1 ring-border sm:p-8">
            <p className="mb-6 text-xs font-semibold tracking-wide text-muted-foreground uppercase">{theme}</p>
            <Specimen />
          </Panel>
        ))}
      </div>
    </div>
  )
}
