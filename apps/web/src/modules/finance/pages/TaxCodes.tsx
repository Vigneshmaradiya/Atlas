import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { allPages } from '@/api/all-pages'
import { done, ok } from '@/api/call'
import type { components } from '@/api/schema'
import { OptionSelect } from '@/components/controls'
import { DataGrid } from '@/components/data-grid/DataGrid'
import type { GridColumn } from '@/components/data-grid/types'
import { ActiveBadge, EmptyState, MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useMe } from '@/shell/me'
import { Field } from '@/components/form'
import { useCompany } from '../CompanyPicker'
import { EntityCell } from '@/components/cells'

type Code = components['schemas']['TaxCode']
const RATE = '[0-9]{1,3}(\\.[0-9]{1,4})?'
const NONE = 'none'

/** Tax codes, groups, tax accounts per company, rounding, exemptions and product defaults (ADR 0020). Rates are data the organisation owns. */
export default function TaxCodes() {
  const qc = useQueryClient()
  const canWrite = useMe().can('tax_code.write')
  const { companyId, picker } = useCompany()
  const codes = useQuery({ queryKey: ['tax-codes'], queryFn: () => ok(api.GET('/tax/codes')) })
  const groups = useQuery({ queryKey: ['tax-groups'], queryFn: () => ok(api.GET('/tax/groups')) })
  const mapped = useQuery({ queryKey: ['tax-code-accounts'], queryFn: () => ok(api.GET('/tax/code-accounts')) })
  const settings = useQuery({ queryKey: ['tax-settings'], queryFn: () => ok(api.GET('/tax/settings')) })
  const accounts = useQuery({ queryKey: ['accounts', companyId], enabled: !!companyId, queryFn: () => ok(api.GET('/accounts', { params: { query: { company_id: companyId } } })) })
  const refresh = async () => { for (const k of ['tax-codes', 'tax-groups', 'tax-code-accounts', 'tax-settings']) await qc.invalidateQueries({ queryKey: [k] }) }
  const fail = (e: Error) => toast.error(e.message)

  const [f, setF] = useState({ code: '', name: '', rate: '', kind: 'output', inclusive: false, from: '', to: '' })
  const create = useMutation({
    mutationFn: () => ok(api.POST('/tax/codes', { body: { code: f.code, name: f.name, rate: f.rate, kind: f.kind, price_inclusive: f.inclusive, valid_from: f.from || null, valid_to: f.to || null } })),
    onSuccess: async () => { toast.success('Tax code created'); setF({ ...f, code: '', name: '', rate: '' }); await refresh() }, onError: fail,
  })
  const toggle = useMutation({
    mutationFn: (c: Code) => ok(api.PATCH('/tax/codes/{id}', { params: { path: { id: c.id } }, body: { active: !c.active } })),
    onSuccess: refresh, onError: fail,
  })
  const presets = useMutation({
    mutationFn: () => ok(api.POST('/tax/presets/load')),
    onSuccess: async (r) => { toast.success(r.created ? `${r.created} illustrative codes loaded` : 'Nothing new to load'); await refresh() }, onError: fail,
  })
  const rounding = useMutation({
    mutationFn: (rounding_mode: string) => ok(api.PUT('/tax/settings', { body: { rounding_mode } })),
    onSuccess: async () => { toast.success('Rounding saved'); await refresh() }, onError: fail,
  })
  const mapAccount = useMutation({
    mutationFn: (v: { id: string; account_id: string }) => ok(api.PUT('/tax/codes/{id}/account', { params: { path: { id: v.id } }, body: { company_id: companyId, account_id: v.account_id } })),
    onSuccess: async () => { toast.success('Tax account saved'); await refresh() }, onError: fail,
  })

  const [g, setG] = useState({ code: '', name: '', compounding: false, ids: [] as string[] })
  const createGroup = useMutation({
    mutationFn: () => ok(api.POST('/tax/groups', { body: { code: g.code, name: g.name, compounding: g.compounding, tax_code_ids: g.ids } })),
    onSuccess: async () => { toast.success('Tax group created'); setG({ code: '', name: '', compounding: false, ids: [] }); await refresh() }, onError: fail,
  })

  const columns: GridColumn<Code>[] = [
    { id: 'code', header: 'Code', kind: 'mono', value: (c) => c.code },
    { id: 'name', header: 'Name', value: (c) => c.name, render: (c) => <span>{c.name}{c.illustrative && !/illustrative/i.test(c.name) && <span className="ml-2 rounded bg-muted px-1.5 py-0.5 text-xs text-muted-foreground">illustrative</span>}</span> },
    { id: 'kind', header: 'Kind', value: (c) => c.kind },
    { id: 'rate', header: 'Rate %', kind: 'number', value: (c) => c.rate },
    { id: 'pricing', header: 'Pricing', value: (c) => (c.price_inclusive ? 'Inclusive' : 'Exclusive') },
    { id: 'valid', header: 'Valid', value: (c) => `${c.valid_from ?? 'always'} to ${c.valid_to ?? 'open'}` },
    { id: 'active', header: 'Status', value: (c) => (c.active ? 'active' : 'inactive'), render: (c) => <ActiveBadge active={c.active} /> },
    { id: 'toggle', header: '', value: () => '', render: (c) => <Button type="button" size="sm" variant="outline" disabled={!canWrite || toggle.isPending} onClick={() => toggle.mutate(c)}>{c.active ? 'Deactivate' : 'Activate'}</Button> },
  ]
  const submit = (e: FormEvent) => { e.preventDefault(); create.mutate() }
  const submitGroup = (e: FormEvent) => { e.preventDefault(); createGroup.mutate() }
  const groupKind = codes.data?.find((c) => c.id === g.ids[0])?.kind
  const accountFor = (id: string) => mapped.data?.find((m) => m.tax_code_id === id && m.company_id === companyId)?.account_id ?? NONE

  return (
    <div className="space-y-8">
      <PageHeader title="Tax codes" description="Tax rates, groups and the accounts tax posts to. Rates and rules are data your organisation owns." actions={picker && <Field label="Company" className="w-60">{picker}</Field>} />
      <MessageStrip tone="warning" title="No compliance claim">Atlas does not know any country's tax law. Nothing here has been reviewed by a tax adviser or accountant. The presets are illustrative samples, not legal advice.</MessageStrip>

      <Section title="Codes" actions={<Button type="button" variant="outline" disabled={!canWrite || presets.isPending} onClick={() => presets.mutate()}>Load illustrative presets</Button>}
        description="Standard 20%, Reduced 5%, Zero 0% and Exempt, each as an output (sales) and an input (purchases) code. Existing codes are never changed.">
        <DataGrid caption="Tax codes" columns={columns} rows={codes.data} getRowId={(c) => c.id} loading={codes.isFetching} error={codes.error} onRetry={() => codes.refetch()} columnPicker={false}
          empty={<EmptyState title="No tax codes yet" hint="Create one below, or load the illustrative presets." />} />
        <form onSubmit={submit} className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4" aria-label="New tax code">
          <h3 className="text-sm font-semibold">New tax code</h3>
          <div className="grid gap-4 sm:grid-cols-3 lg:grid-cols-6">
            <div className="space-y-1.5"><Label htmlFor="tc-code">Code</Label><Input id="tc-code" required maxLength={20} value={f.code} onChange={(e) => setF({ ...f, code: e.target.value })} /></div>
            <div className="space-y-1.5 lg:col-span-2"><Label htmlFor="tc-name">Name</Label><Input id="tc-name" required maxLength={100} value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} /></div>
            <div className="space-y-1.5"><Label htmlFor="tc-rate">Rate %</Label><Input id="tc-rate" required inputMode="decimal" pattern={RATE} value={f.rate} onChange={(e) => setF({ ...f, rate: e.target.value })} /></div>
            <div className="space-y-1.5"><Label>Kind</Label><OptionSelect label="Kind" value={f.kind} onChange={(v) => setF({ ...f, kind: v })} options={[{ value: 'output', label: 'Output (sales)' }, { value: 'input', label: 'Input (purchases)' }]} /></div>
            <label className="flex items-end gap-2 pb-2 text-sm"><input type="checkbox" checked={f.inclusive} onChange={(e) => setF({ ...f, inclusive: e.target.checked })} />Prices include tax</label>
            <div className="space-y-1.5"><Label htmlFor="tc-from">Valid from</Label><Input id="tc-from" type="date" value={f.from} onChange={(e) => setF({ ...f, from: e.target.value })} /></div>
            <div className="space-y-1.5"><Label htmlFor="tc-to">Valid to</Label><Input id="tc-to" type="date" value={f.to} onChange={(e) => setF({ ...f, to: e.target.value })} /></div>
          </div>
          <p className="text-xs text-muted-foreground">Inclusive pricing is for sales documents; purchase orders and supplier invoices refuse it in this release. Documents keep the rate they used when a code is edited later.</p>
          <div className="flex justify-end"><Button type="submit" disabled={!canWrite || create.isPending}>Create code</Button></div>
        </form>
      </Section>

      <Section title="Tax accounts" description="The account each code posts to for the selected company. An output code needs a liability account, an input code an asset account. Posting an invoice that uses a code with no account is refused.">
        {(codes.data ?? []).length === 0 && <p className="text-sm text-muted-foreground">Create a tax code first.</p>}
        <div className="grid gap-3 sm:grid-cols-2">
          {(codes.data ?? []).map((c) => (
            <div key={c.id} className="space-y-1.5 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-3">
              <Label>{c.code} <span className="text-muted-foreground">({c.kind})</span></Label>
              <OptionSelect label={`Account for ${c.code}`} className="w-full" value={accountFor(c.id)} onChange={(v) => v !== NONE && mapAccount.mutate({ id: c.id, account_id: v })}
                options={[{ value: NONE, label: 'Not set' }, ...(accounts.data ?? []).filter((a) => a.account_type === (c.kind === 'output' ? 'liability' : 'asset') && a.postable && a.active).map((a) => ({ value: a.id, label: `${a.code} ${a.name}` }))]} />
            </div>
          ))}
        </div>
      </Section>

      <Section title="Groups" description="Several codes of one kind on one line, added together or compounding (each tax is charged on the amount plus the taxes before it).">
        <ul className="space-y-1 text-sm" aria-label="Tax groups">
          {(groups.data ?? []).map((x) => <li key={x.id}><EntityCell codeFirst code={x.code} name={x.name} />: {x.members.map((m) => `${m.code} ${m.rate}%`).join(x.compounding ? ' then ' : ' + ')} ({x.kind}, {x.compounding ? 'compounding' : 'additive'})</li>)}
          {groups.data?.length === 0 && <li className="text-muted-foreground">No groups yet.</li>}
        </ul>
        <form onSubmit={submitGroup} className="space-y-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4" aria-label="New tax group">
          <div className="grid gap-4 sm:grid-cols-3">
            <div className="space-y-1.5"><Label htmlFor="tg-code">Group code</Label><Input id="tg-code" required maxLength={20} value={g.code} onChange={(e) => setG({ ...g, code: e.target.value })} /></div>
            <div className="space-y-1.5"><Label htmlFor="tg-name">Name</Label><Input id="tg-name" required maxLength={100} value={g.name} onChange={(e) => setG({ ...g, name: e.target.value })} /></div>
            <label className="flex items-end gap-2 pb-2 text-sm"><input type="checkbox" checked={g.compounding} onChange={(e) => setG({ ...g, compounding: e.target.checked })} />Compounding</label>
          </div>
          <fieldset className="flex flex-wrap gap-4"><legend className="mb-1 text-sm font-medium">Codes, in the order they apply</legend>
            {(codes.data ?? []).filter((c) => c.active && (!groupKind || c.kind === groupKind)).map((c) => (
              <label key={c.id} className="flex items-center gap-2 text-sm"><input type="checkbox" checked={g.ids.includes(c.id)} onChange={(e) => setG({ ...g, ids: e.target.checked ? [...g.ids, c.id] : g.ids.filter((i) => i !== c.id) })} />{c.code} {c.rate}%</label>
            ))}
          </fieldset>
          <div className="flex justify-end"><Button type="submit" disabled={!canWrite || createGroup.isPending || g.ids.length === 0}>Create group</Button></div>
        </form>
      </Section>

      <Section title="Rounding" description="Tax is rounded half-up to 2 decimal places. Per line rounds each line's tax; per document rounds each code's total once.">
        <div className="max-w-xs"><OptionSelect label="Rounding mode" className="w-full" value={settings.data?.rounding_mode ?? 'line'} onChange={(v) => canWrite && rounding.mutate(v)}
          options={[{ value: 'line', label: 'Per line' }, { value: 'document', label: 'Per document' }]} /></div>
      </Section>

      <Exemptions canWrite={canWrite} codes={codes.data ?? []} />
    </div>
  )
}

/** Customer and supplier exemptions (a flag and a reason) and a product's default tax codes. */
function Exemptions({ canWrite, codes }: { canWrite: boolean; codes: Code[] }) {
  const [party, setParty] = useState<'customer' | 'supplier'>('customer')
  const [partyId, setPartyId] = useState('')
  const [exempt, setExempt] = useState(true)
  const [reason, setReason] = useState('')
  const customers = useQuery({ queryKey: ['customers', 'options'], queryFn: () => allPages((o) => ok(api.GET('/customers', { params: { query: { limit: 200, offset: o, active: true } } }))) })
  const suppliers = useQuery({ queryKey: ['suppliers', 'options'], queryFn: () => allPages((o) => ok(api.GET('/suppliers', { params: { query: { active: true, limit: 200, offset: o, sort: 'name' } } }))) })
  const list = (party === 'customer' ? customers.data : suppliers.data) ?? []
  const id = partyId || list[0]?.id || ''
  const current = useQuery({ queryKey: ['tax-exemption', party, id], enabled: !!id, queryFn: () => ok(api.GET('/tax/exemptions/{party}/{id}', { params: { path: { party, id } } })) })
  const qc = useQueryClient()
  const save = useMutation({
    mutationFn: () => done(api.PUT('/tax/exemptions/{party}/{id}', { params: { path: { party, id } }, body: { exempt, reason: reason || null } })),
    onSuccess: async () => { toast.success('Exemption saved'); await qc.invalidateQueries({ queryKey: ['tax-exemption'] }) }, onError: (e) => toast.error(e.message),
  })

  const products = useQuery({ queryKey: ['products', 'options'], queryFn: () => allPages((o) => ok(api.GET('/products', { params: { query: { limit: 200, offset: o, sort: 'name' } } }))) })
  const [productId, setProductId] = useState('')
  const pid = productId || products.data?.[0]?.id || ''
  const defaults = useQuery({ queryKey: ['tax-product-defaults', pid], enabled: !!pid, queryFn: () => ok(api.GET('/tax/product-defaults/{id}', { params: { path: { id: pid } } })) })
  const [out, setOut] = useState<string | null>(null)
  const [inp, setInp] = useState<string | null>(null)
  const outV = out ?? defaults.data?.output_tax_code_id ?? NONE
  const inV = inp ?? defaults.data?.input_tax_code_id ?? NONE
  const saveDefaults = useMutation({
    mutationFn: () => done(api.PUT('/tax/product-defaults/{id}', { params: { path: { id: pid } }, body: { output_tax_code_id: outV === NONE ? null : outV, input_tax_code_id: inV === NONE ? null : inV } })),
    onSuccess: async () => { toast.success('Product defaults saved'); setOut(null); setInp(null); await qc.invalidateQueries({ queryKey: ['tax-product-defaults'] }) }, onError: (e) => toast.error(e.message),
  })
  const codeOptions = (kind: string) => [{ value: NONE, label: 'None' }, ...codes.filter((c) => c.kind === kind && c.active).map((c) => ({ value: c.id, label: `${c.code} ${c.rate}%` }))]

  return (
    <>
      <Section title="Exemptions" description="An exempt customer or supplier gets no tax on new documents. A reason is required.">
        <div className="grid gap-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 sm:grid-cols-4">
          <OptionSelect label="Party type" className="w-full" value={party} onChange={(v) => { setParty(v as 'customer' | 'supplier'); setPartyId('') }} options={[{ value: 'customer', label: 'Customer' }, { value: 'supplier', label: 'Supplier' }]} />
          <OptionSelect label="Party" className="w-full" value={id} onChange={setPartyId} options={list.map((p) => ({ value: p.id, label: `${p.name} (${p.code})` }))} />
          <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={exempt} onChange={(e) => setExempt(e.target.checked)} />Exempt</label>
          <Input aria-label="Exemption reason" placeholder="Reason" maxLength={200} value={reason} onChange={(e) => setReason(e.target.value)} />
          <p className="text-xs text-muted-foreground sm:col-span-3">{current.data ? (current.data.exempt ? `Currently exempt: ${current.data.reason}` : 'Currently taxed as usual.') : ''}</p>
          <div className="flex justify-end"><Button type="button" disabled={!canWrite || !id || save.isPending} onClick={() => save.mutate()}>Save exemption</Button></div>
        </div>
      </Section>
      <Section title="Product defaults" description="Used by document lines that name no tax. A product is sold with its output code and bought with its input code.">
        <div className="grid gap-4 rounded-card bg-card shadow-soft ring-1 ring-border/70 p-4 sm:grid-cols-4">
          <OptionSelect label="Product" className="w-full" value={pid} onChange={(v) => { setProductId(v); setOut(null); setInp(null) }} options={(products.data ?? []).map((p) => ({ value: p.id, label: `${p.name} (${p.sku})` }))} />
          <OptionSelect label="Default output code" className="w-full" value={outV} onChange={setOut} options={codeOptions('output')} />
          <OptionSelect label="Default input code" className="w-full" value={inV} onChange={setInp} options={codeOptions('input')} />
          <div className="flex justify-end"><Button type="button" disabled={!canWrite || !pid || saveDefaults.isPending} onClick={() => saveDefaults.mutate()}>Save defaults</Button></div>
        </div>
      </Section>
    </>
  )
}
