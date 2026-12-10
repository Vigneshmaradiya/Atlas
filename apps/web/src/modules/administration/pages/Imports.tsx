import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Upload } from 'lucide-react'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { components } from '@/api/schema'
import { MessageStrip, PageHeader, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Label } from '@/components/ui/label'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Textarea } from '@/components/ui/textarea'
import { formatDateTime } from '@/lib/format'

type Report = components['schemas']['ImportReport']
type Record_ = components['schemas']['ImportRecord']
type Body = components['schemas']['ImportRequest']

type Field = { name: string; required?: boolean; example: string }
const ENTITIES: Record<string, { label: string; fields: Field[] }> = {
  suppliers: { label: 'Suppliers', fields: [
    { name: 'code', required: true, example: 'SUP-001' }, { name: 'name', required: true, example: 'Acme Metals' },
    { name: 'email', example: 'sales@acme.example' }, { name: 'phone', example: '+91 98765 43210' }] },
  products: { label: 'Products', fields: [
    { name: 'sku', required: true, example: 'BOLT-M8' }, { name: 'name', required: true, example: 'M8 bolt' },
    { name: 'unit_code', required: true, example: 'PCS' }] },
  customers: { label: 'Customers', fields: [
    { name: 'code', required: true, example: 'CUS-001' }, { name: 'name', required: true, example: 'Globex Ltd' },
    { name: 'email', example: 'ap@globex.example' }, { name: 'phone', example: '' },
    { name: 'payment_terms_days', example: '30' }, { name: 'credit_limit', example: '50000.00' }] },
  'unit-conversions': { label: 'Unit conversions', fields: [
    { name: 'from_unit_code', required: true, example: 'BOX' }, { name: 'to_unit_code', required: true, example: 'PCS' },
    { name: 'factor', required: true, example: '12' }] },
}
const MAX_ROWS = 5000

/** Minimal CSV reader: quoted fields, doubled quotes, commas and line breaks inside quotes, CRLF. */
function parseCsv(text: string): string[][] {
  const rows: string[][] = []
  let row: string[] = [], cell = '', q = false
  const t = text.replace(/^﻿/, '')
  for (let i = 0; i < t.length; i++) {
    const c = t[i]
    if (q) {
      if (c === '"' && t[i + 1] === '"') { cell += '"'; i++ } else if (c === '"') q = false; else cell += c
    } else if (c === '"') q = true
    else if (c === ',') { row.push(cell); cell = '' }
    else if (c === '\n' || c === '\r') {
      if (c === '\r' && t[i + 1] === '\n') i++
      row.push(cell); rows.push(row); row = []; cell = ''
    } else cell += c
  }
  if (cell !== '' || row.length) { row.push(cell); rows.push(row) }
  return rows.filter((r) => r.some((c) => c.trim() !== ''))
}

const csvCell = (v: string) => (/[",\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v)
function downloadTemplate(entity: string) {
  const f = ENTITIES[entity].fields
  const csv = `${f.map((x) => x.name).join(',')}\n${f.map((x) => csvCell(x.example)).join(',')}\n`
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([csv], { type: 'text/csv' }))
  a.download = `${entity}-template.csv`
  a.click()
  URL.revokeObjectURL(a.href)
}

const norm = (s: string) => s.trim().toLowerCase().replace(/[\s-]+/g, '_')
const selectCls = 'h-9 w-full rounded-md border bg-background px-2 text-sm'

function History() {
  const q = useQuery({ queryKey: ['imports'], queryFn: () => ok(api.GET('/imports')) })
  const rows: Record_[] = q.data ?? []
  return (
    <Section title="History">
      {rows.length === 0 ? <p className="text-sm text-muted-foreground">No imports yet.</p> : (
        <Table>
          <TableHeader><TableRow>
            <TableHead>When</TableHead><TableHead>Data</TableHead><TableHead>By</TableHead><TableHead>Status</TableHead>
            <TableHead className="text-right">Rows</TableHead><TableHead className="text-right">Created</TableHead>
            <TableHead className="text-right">Skipped</TableHead><TableHead className="text-right">Errors</TableHead>
          </TableRow></TableHeader>
          <TableBody>{rows.map((r) => (
            <TableRow key={r.id}>
              <TableCell>{formatDateTime(r.created_at)}</TableCell>
              <TableCell>{ENTITIES[r.entity]?.label ?? r.entity}</TableCell>
              <TableCell>{r.created_by_email ?? r.created_by}</TableCell>
              <TableCell className={r.status === 'completed' ? 'font-semibold text-success' : 'font-semibold text-destructive'}>{r.status === 'completed' ? 'Completed' : 'Rejected'}</TableCell>
              <TableCell className="text-right">{r.total_rows}</TableCell><TableCell className="text-right">{r.created_rows}</TableCell>
              <TableCell className="text-right">{r.skipped_rows}</TableCell><TableCell className="text-right">{r.error_rows}</TableCell>
            </TableRow>))}</TableBody>
        </Table>)}
    </Section>
  )
}

export default function Imports() {
  const qc = useQueryClient()
  const [entity, setEntity] = useState('suppliers')
  const [text, setText] = useState('')
  const [map, setMap] = useState<Record<number, string>>({})
  const [skip, setSkip] = useState(false)
  const [report, setReport] = useState<Report | null>(null)
  const [checked, setChecked] = useState(false)

  const { fields } = ENTITIES[entity]
  const table = useMemo(() => parseCsv(text), [text])
  const header = table[0] ?? []
  const data = table.slice(1)
  const options = (h: string) => [...fields.map((f) => f.name), ...(h.trim().startsWith('ext.') ? [h.trim()] : [])]
  const auto = (hs: string[], ent: string) => Object.fromEntries(hs.map((h, i) => {
    const hit = options(h).find((o) => o === h.trim() || norm(o) === norm(h))
    return [i, hit && (ENTITIES[ent].fields.some((f) => f.name === hit) || hit.startsWith('ext.')) ? hit : '']
  }))
  const mapped = new Set(Object.values(map).filter(Boolean))
  const missing = fields.filter((f) => f.required && !mapped.has(f.name))
  const tooMany = data.length > MAX_ROWS
  const ready = data.length > 0 && !tooMany && missing.length === 0

  const body = (): Body => ({
    skip_existing: skip,
    rows: data.map((r) => Object.fromEntries(Object.entries(map).filter(([, f]) => f).map(([i, f]) => [f, r[Number(i)] ?? '']))),
  })
  const reset = () => { setReport(null); setChecked(false) }
  const load = (t: string) => { setText(t); setMap(auto(parseCsv(t)[0] ?? [], entity)); reset() }

  const validate = useMutation({
    mutationFn: () => ok(api.POST('/imports/{entity}/validate', { params: { path: { entity } }, body: body() })),
    onSuccess: (r) => { setReport(r); setChecked(true) },
    onError: (e) => toast.error(e.message),
  })
  const run = useMutation({
    mutationFn: () => ok(api.POST('/imports/{entity}', { params: { path: { entity } }, body: body() })),
    onSuccess: (r) => {
      setReport(r)
      if (r.committed) { toast.success(`Imported ${r.created} rows`); setText(''); setMap({}); setChecked(false) }
      void qc.invalidateQueries({ queryKey: ['imports'] })
    },
    onError: (e) => toast.error(e.message),
  })
  const issues = report?.issues ?? []

  return (
    <div className="space-y-6">
      <PageHeader title="Data import" description="Bring master data in from a CSV file. Every row goes through the same rules as adding a record by hand. If any row fails, nothing is imported." />

      <Section title="1. Choose what to import">
        <div className="flex flex-wrap items-end gap-3">
          <div className="w-56 space-y-1.5">
            <Label htmlFor="imp-entity">Data</Label>
            <select id="imp-entity" className={selectCls} value={entity} onChange={(e) => { setEntity(e.target.value); setText(''); setMap({}); reset() }}>
              {Object.entries(ENTITIES).map(([k, v]) => <option key={k} value={k}>{v.label}</option>)}
            </select>
          </div>
          <Button variant="outline" onClick={() => downloadTemplate(entity)}><Download className="size-4" aria-hidden />Download template</Button>
        </div>
        <p className="text-sm text-muted-foreground">Columns: {fields.map((f) => f.name + (f.required ? ' (required)' : '')).join(', ')}.
          {(entity === 'suppliers' || entity === 'products') && ' Custom fields: add a column named ext.<field key>.'} Up to {MAX_ROWS} rows.</p>
      </Section>

      <Section title="2. Add the CSV">
        <div className="space-y-1.5">
          <Label htmlFor="imp-file">Upload a file</Label>
          <input id="imp-file" type="file" accept=".csv,text/csv" className="block text-sm"
            onChange={(e) => { const f = e.target.files?.[0]; if (f) void f.text().then(load) }} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="imp-text">Or paste it here (first line is the header)</Label>
          <Textarea id="imp-text" rows={6} className="font-mono text-xs" value={text} onChange={(e) => load(e.target.value)} />
        </div>
        {tooMany && <MessageStrip tone="error">This file has {data.length} rows. The limit is {MAX_ROWS}; split it.</MessageStrip>}
      </Section>

      {header.length > 0 && (
        <Section title="3. Match columns" description={`${data.length} data rows found.`}>
          <div className="grid max-w-3xl gap-2 sm:grid-cols-2">
            {header.map((h, i) => (
              <div key={i} className="flex items-center gap-2">
                <Label htmlFor={`imp-map-${i}`} className="w-40 shrink-0 truncate font-mono text-xs" title={h}>{h || `(column ${i + 1})`}</Label>
                <select id={`imp-map-${i}`} aria-label={`Field for column ${h}`} className={selectCls} value={map[i] ?? ''}
                  onChange={(e) => { setMap({ ...map, [i]: e.target.value }); reset() }}>
                  <option value="">Ignore this column</option>
                  {options(h).map((o) => <option key={o} value={o}>{o}</option>)}
                </select>
              </div>))}
          </div>
          {missing.length > 0 && <MessageStrip tone="warning">Not matched yet: {missing.map((f) => f.name).join(', ')}.</MessageStrip>}
        </Section>)}

      {report?.committed && <MessageStrip tone="success" title="Import complete">{report.created} created, {report.skipped} skipped.</MessageStrip>}

      {ready && (
        <Section title="4. Check, then import">
          <div className="flex items-center gap-2">
            <Checkbox id="imp-skip" checked={skip} onCheckedChange={(v) => { setSkip(v === true); reset() }} />
            <Label htmlFor="imp-skip">Skip rows whose code already exists (otherwise they are reported as conflicts)</Label>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button variant="outline" disabled={validate.isPending} onClick={() => validate.mutate()}>Check file</Button>
            <Button disabled={!checked || issues.length > 0 || run.isPending} onClick={() => run.mutate()}><Upload className="size-4" aria-hidden />Import {data.length} rows</Button>
          </div>
          {report && !report.committed && (issues.length === 0
              ? <MessageStrip tone="success" title="No problems found">{report.created} would be created, {report.skipped} skipped. Nothing has been written yet.</MessageStrip>
              : <MessageStrip tone="error" title={`${issues.length} problem${issues.length === 1 ? '' : 's'} found. Nothing was imported.`}>Fix the file and check it again.</MessageStrip>)}
          {issues.length > 0 && (
            <Table aria-label="Problems found">
              <TableHeader><TableRow><TableHead>Row</TableHead><TableHead>Code</TableHead><TableHead>Kind</TableHead><TableHead>Problem</TableHead></TableRow></TableHeader>
              <TableBody>{issues.slice(0, 500).map((x, i) => (
                <TableRow key={i}><TableCell>{x.row}</TableCell><TableCell className="font-mono">{x.code}</TableCell>
                  <TableCell>{x.kind === 'conflict' ? 'Conflict' : 'Error'}</TableCell><TableCell>{x.message}</TableCell></TableRow>))}</TableBody>
            </Table>)}
          {issues.length > 500 && <p className="text-sm text-muted-foreground">Showing the first 500 problems.</p>}
        </Section>)}

      <History />
    </div>
  )
}
