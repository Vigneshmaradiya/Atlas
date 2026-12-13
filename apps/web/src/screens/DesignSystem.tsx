import { Plus, Trash2 } from 'lucide-react'
import type { ReactNode } from 'react'
import { OptionSelect, SearchField } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { Field, FormGrid } from '@/components/form'
import { MessageStrip, PageHeader, StatusBadge } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { CurrencySelect } from '@/components/currency-select'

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

function Block({ title, rule, children }: { title: string; rule: string; children: ReactNode }) {
  return (
    <section className="space-y-3">
      <div><h2 className="text-base font-semibold">{title}</h2><p className="text-sm text-muted-foreground">{rule}</p></div>
      <div className="rounded-xl border bg-card p-4">{children}</div>
    </section>
  )
}

const SCALE = [4, 8, 12, 16, 24, 32]
const SPECS: [string, string, string][] = [
  ['Control height', '36px', '--sapElement_Height 2.25rem'],
  ['Text', '14px, 72 typeface', '--sapFontSize .875rem'],
  ['Shell bar', '52px, white', '--_ui5_shellbar_root_height 3.25rem'],
  ['Side navigation', '256px, 64px collapsed', '--_ui5_side_navigation_width 16rem'],
  ['Table row, header', '44px, 40px', 'row 2.75rem (Bar and list line height)'],
  ['Page background, panel', '#f5f6f7, white', '--sapBackgroundColor, --sapBaseColor'],
  ['Text, label', '#131e29, #556b82', '--sapTextColor, --sapContent_LabelColor'],
  ['Field border', '#556b81, 4px radius', '--sapField_BorderColor'],
  ['Button radius', '8px', '--sapButton_BorderCornerRadius .5rem'],
  ['Focus ring', '2px solid #0032a5', '--sapContent_FocusColor'],
  ['Page padding', '16, 32, 48px at 600, 1024, 1440', 'DynamicPage title and header padding S, M, XL'],
  ['Message strip fills', 'info, success, warning, error', '--sapInformationBackground and the others'],
]

/** The rules every screen is built from, shown with the real components. Change a rule once, every screen follows. */
export default function DesignSystem() {
  return (
    <div className="space-y-8">
      <PageHeader title="Design system" description="One set of rules for every Atlas screen. Everything below is the real component, not a picture of it." actions={<Button><Plus className="size-4" aria-hidden />Primary action</Button>} />

      <Block title="Foundations" rule="Taken from SAP Horizon (theming-base-content and ui5-webcomponents, Apache-2.0). The accent is Atlas blue; SAP's brand colour and logos are not used.">
        <dl className="grid gap-x-8 gap-y-2 text-sm sm:grid-cols-2">
          {SPECS.map(([k, v, src]) => (
            <div key={k} className="flex items-baseline justify-between gap-4 border-b py-1.5"><dt className="text-muted-foreground">{k}</dt><dd className="text-right"><span className="font-medium tabular-nums">{v}</span> <span className="block text-xs text-muted-foreground">{src}</span></dd></div>
          ))}
        </dl>
        <div className="mt-4 flex flex-wrap items-end gap-6">
          {SCALE.map((n) => <div key={n} className="space-y-1 text-xs text-muted-foreground"><div className="bg-primary/80" style={{ width: n, height: n }} />{n}px</div>)}
        </div>
      </Block>

      <Block title="Buttons" rule="One primary per screen, at the top right of its page or the bottom right of its form. Secondary for the rest, ghost for quiet ones. Icon buttons carry a name.">
        <div className="flex flex-wrap items-center gap-2">
          <Button>Primary</Button><Button variant="outline">Secondary</Button><Button variant="ghost">Quiet</Button>
          <Button variant="destructive">Delete</Button><Button disabled>Disabled</Button>
          <Button variant="outline" size="icon" aria-label="Remove"><Trash2 className="size-4" aria-hidden /></Button>
          <Button variant="outline" size="sm">Small, inside tables</Button>
        </div>
      </Block>

      <Block title="Form" rule="Label above the control, hint or error below it, never inside a row. Two columns from 640px, labels on one line, fields top-aligned so a hint never moves its neighbour.">
        <FormGrid>
          <Field label="Supplier" htmlFor="d-s"><OptionSelect label="Supplier" value="a" onChange={() => {}} className="w-full" options={[{ value: 'a', label: 'Northwind Fasteners' }, { value: 'b', label: 'Harbor Steel' }]} /></Field>
          <Field label="Order date" htmlFor="d-d" hint="Defaults to today"><Input id="d-d" defaultValue="2026-12-07" /></Field>
          <Field label="Reference" htmlFor="d-r"><Input id="d-r" placeholder="Your own number" /></Field>
          <Field label="Currency" htmlFor="d-c" hint="Searchable, from the ISO 4217 list"><CurrencySelect id="d-c" label="Currency" value="INR" onChange={() => {}} /></Field>
          <div className="sm:col-span-2"><Field label="Notes" htmlFor="d-n"><Textarea id="d-n" rows={2} /></Field></div>
        </FormGrid>
        <div className="mt-4 flex justify-end gap-2 border-t pt-4"><Button variant="ghost">Cancel</Button><Button>Save</Button></div>
      </Block>

      <Block title="List" rule="Filters on a grey band, then the title with its count, then the table. Numbers right-aligned, one row height, the pager under the table.">
        <DataGrid caption="Example orders" columns={COLUMNS} rows={ROWS} getRowId={(r) => r.no} title="Purchase orders" toolbar={<><SearchField label="Search example orders" value="" onSearch={() => {}} placeholder="Search number or supplier" /></>} />
      </Block>

      <Block title="Messages" rule="A strip sits above the content it concerns and says what to do. Toasts only confirm an action that already happened.">
        <div className="space-y-2">
          <MessageStrip tone="info">Information: what is true right now.</MessageStrip>
          <MessageStrip tone="success">Success: the policy was saved.</MessageStrip>
          <MessageStrip tone="warning" title="Needs attention">Warning: three orders are over their approval limit.</MessageStrip>
          <MessageStrip tone="error">Error: the order could not be saved. Check the quantity on line 2.</MessageStrip>
        </div>
      </Block>
    </div>
  )
}
