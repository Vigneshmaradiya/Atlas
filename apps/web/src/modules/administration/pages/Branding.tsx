import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'
import { ApiFailure, ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { Field } from '@/components/form'
import { ErrorState, MessageStrip, PageHeader, Section, TableSkeleton } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { authedFetch, useBranding, useLogoUrl } from '@/lib/branding'
import { useMe } from '@/shell/me'
import { GuidePanel } from '@/components/guide'
import { branding as guide } from '@/help/organisation'

type Branding = components['schemas']['Branding']

const DOCS = [
  ['quotation', 'Quotation'], ['sales_order', 'Sales order'], ['customer_invoice', 'Customer invoice'], ['delivery', 'Delivery note'],
  ['purchase_order', 'Purchase order'], ['supplier_invoice', 'Supplier invoice'], ['journal_entry', 'Journal entry'],
  ['production_order', 'Production order'], ['customer_statement', 'Customer statement'],
] as const

function Logo({ branding, canWrite }: { branding: Branding; canWrite: boolean }) {
  const qc = useQueryClient()
  const url = useLogoUrl()
  const refresh = (b: Branding) => qc.setQueryData(['branding'], b)
  const upload = useMutation({
    mutationFn: async (file: File) => {
      const r = await authedFetch('/branding/logo', { method: 'PUT', body: file, headers: { 'Content-Type': 'application/octet-stream' } })
      const body = await r.json().catch(() => undefined)
      if (!r.ok) throw new ApiFailure(r.status, body?.error?.message)
      return body as Branding
    },
    onSuccess: (b) => { refresh(b); toast.success('Logo saved') },
  })
  const remove = useMutation({
    mutationFn: () => ok(api.DELETE('/branding/logo')),
    onSuccess: (b) => { refresh(b); toast.success('Logo removed') },
  })
  return (
    <Section title="Logo" description="PNG, JPEG, WebP or a plain SVG, up to 512 KB. It is printed in the header of every document.">
      <div className="flex flex-wrap items-center gap-4">
        <div className="grid h-20 w-40 place-items-center rounded-lg border bg-white">
          {url ? <img src={url} alt="Current logo" className="max-h-16 max-w-36 object-contain" /> : <span className="text-xs text-muted-foreground">No logo</span>}
        </div>
        {canWrite && (
          <div className="flex flex-wrap items-center gap-2">
            <Input type="file" aria-label="Upload logo" className="w-72" accept="image/png,image/jpeg,image/webp,image/svg+xml" disabled={upload.isPending}
              onChange={(e) => { const f = e.target.files?.[0]; if (f) upload.mutate(f); e.target.value = '' }} />
            {branding.has_logo && <Button variant="outline" disabled={remove.isPending} onClick={() => remove.mutate()}>Remove logo</Button>}
          </div>
        )}
      </div>
      {(upload.error || remove.error) && <MessageStrip tone="error" className="mt-3">{(upload.error ?? remove.error)?.message}</MessageStrip>}
    </Section>
  )
}

function Form({ branding, canWrite, example }: { branding: Branding; canWrite: boolean; example: boolean }) {
  const qc = useQueryClient()
  const [f, setF] = useState({
    legal_name: branding.legal_name, address: branding.address_lines.join('\n'), tax_number: branding.tax_number, footer_text: branding.footer_text,
    accent_colour: branding.accent_colour, show_logo_in_shell: branding.show_logo_in_shell,
  })
  const [texts, setTexts] = useState<Record<string, string>>(() => (example ? { ...branding.doc_texts, customer_invoice: 'Payment within 30 days of the invoice date. Late payment bears interest of 1% per month.' } : branding.doc_texts))
  const save = useMutation({
    mutationFn: () => ok(api.PUT('/branding', { body: {
      legal_name: f.legal_name, address_lines: f.address.split('\n'), tax_number: f.tax_number, footer_text: f.footer_text,
      accent_colour: f.accent_colour, show_logo_in_shell: f.show_logo_in_shell,
      // A blank text clears that document type's text on the server.
      doc_texts: Object.fromEntries(DOCS.map(([id]) => [id, texts[id] ?? ''])),
    } })),
    onSuccess: (b) => { qc.setQueryData(['branding'], b); toast.success('Branding saved') },
  })
  const set = (k: keyof typeof f, v: string | boolean) => setF((x) => ({ ...x, [k]: v }))
  return (
    <form className="max-w-2xl space-y-5" onSubmit={(e) => { e.preventDefault(); save.mutate() }}>
      <fieldset disabled={!canWrite} className="space-y-5">
        <Field label="Legal name" htmlFor="br-name" hint="Printed at the top of documents. Empty uses the organisation name.">
          <Input id="br-name" maxLength={200} value={f.legal_name} onChange={(e) => set('legal_name', e.target.value)} />
        </Field>
        <Field label="Address" htmlFor="br-address" hint="Up to 6 lines.">
          <Textarea id="br-address" rows={4} value={f.address} onChange={(e) => set('address', e.target.value)} />
        </Field>
        <Field label="Tax or registration number" htmlFor="br-tax" hint="For example GSTIN, VAT number or company registration. Printed as typed.">
          <Input id="br-tax" maxLength={100} value={f.tax_number} onChange={(e) => set('tax_number', e.target.value)} />
        </Field>
        <Field label="Footer text" htmlFor="br-footer" hint="Printed at the foot of every page.">
          <Input id="br-footer" maxLength={500} value={f.footer_text} onChange={(e) => set('footer_text', e.target.value)} />
        </Field>
        <Field label="Accent colour" htmlFor="br-colour" hint="Used for the document title and table headings. Pick one dark enough to print in white text.">
          <div className="flex items-center gap-2">
            <input type="color" aria-label="Pick accent colour" className="h-9 w-12 rounded-md border" value={f.accent_colour} onChange={(e) => set('accent_colour', e.target.value)} />
            <Input id="br-colour" className="w-32 font-mono" maxLength={7} value={f.accent_colour} onChange={(e) => set('accent_colour', e.target.value)} />
          </div>
        </Field>
        <label className="flex items-center gap-3 text-sm">
          <input type="checkbox" className="size-4" checked={f.show_logo_in_shell} onChange={(e) => set('show_logo_in_shell', e.target.checked)} />
          Show the logo in the top bar
        </label>
        <Section title="Terms and legal text" description="Printed under the lines of that kind of document, for example payment terms on an invoice. Leave blank for none.">
          <div className="space-y-4">
            {DOCS.map(([id, label]) => (
              <Field key={id} label={label} htmlFor={`br-doc-${id}`}>
                <Textarea id={`br-doc-${id}`} rows={2} maxLength={2000} value={texts[id] ?? ''} onChange={(e) => setTexts((t) => ({ ...t, [id]: e.target.value }))} />
              </Field>
            ))}
          </div>
        </Section>
      </fieldset>
      {save.error && <MessageStrip tone="error">{save.error.message}</MessageStrip>}
      {canWrite && <Button type="submit" disabled={save.isPending}>Save</Button>}
    </form>
  )
}

/** The organisation's identity on printed documents: letterhead, logo, accent colour and legal text (ADR 0044). */
export default function BrandingPage() {
  const { can } = useMe()
  const q = useBranding()
  const [example, setExample] = useState(0) // each use of the guide's example rebuilds the form from the example text
  const canWrite = can('branding.write')
  return (
    <div className="space-y-6">
      <PageHeader title="Branding" description="How your organisation appears on printed documents. Use the Print button on a document, then choose Save as PDF to make a file." />
      <GuidePanel topic={guide} onUseExample={canWrite ? () => setExample(example + 1) : undefined} />
      {q.error && <ErrorState error={q.error} onRetry={() => q.refetch()} />}
      {q.isPending && <TableSkeleton rows={4} cols={2} />}
      {q.data && <div className="space-y-6"><Logo branding={q.data} canWrite={canWrite} /><Form key={q.data.legal_name + q.data.accent_colour + JSON.stringify(q.data.doc_texts) + example} example={example > 0} branding={q.data} canWrite={canWrite} /></div>}
    </div>
  )
}
