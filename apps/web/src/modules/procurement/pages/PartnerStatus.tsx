import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { MessageStrip, Section } from '@/components/page'
import { Button } from '@/components/ui/button'
import { formatDate, formatDateTime } from '@/lib/format'
import { usePoPartner, type Detail, type Event, type ShipSuggestion } from '@/lib/po-partner'
import { useMe } from '@/shell/me'

function describe(e: Event): { title: string; body?: string; link?: { to: string; label: string } } {
  const d = e.detail as Detail
  switch (e.kind) {
    case 'sent': return { title: 'Sent to the supplier' }
    case 'confirmed': return { title: 'Confirmed by the supplier', body: (d.lines ?? []).map((l) => `line ${l.line_no}: ${Number(l.quantity)}${l.date ? ` by ${formatDate(l.date)}` : ''}`).join('; ') }
    case 'rejected': return { title: 'Rejected by the supplier', body: d.reason ?? undefined }
    case 'shipped': return { title: 'Shipped', body: [`Ship date ${d.ship_date ? formatDate(d.ship_date) : ''}`, d.expected_arrival ? `expected ${formatDate(d.expected_arrival)}` : '', d.reference ? `reference ${d.reference}` : ''].filter(Boolean).join(', ') }
    default: return { title: 'Invoice received as a draft', body: d.invoice_number ? `Supplier's number ${d.invoice_number}. It still needs your three-way match and posting.` : undefined, link: d.invoice_id ? { to: `/supplier-invoices/${d.invoice_id}`, label: 'Open the draft invoice' } : undefined }
  }
}

/** The partner side of a purchase order: send it to a connected supplier, and the timeline of what they answered. */
export function PartnerStatus({ id, status, onSuggest }: { id: string; status: string; onSuggest: (s: ShipSuggestion) => void }) {
  const qc = useQueryClient()
  const { can } = useMe()
  const partner = usePoPartner(id)
  const send = useMutation({
    mutationFn: () => ok(api.POST('/purchase-orders/{id}/send-to-supplier', { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['purchase-order', id, 'partner'] }),
  })
  const p = partner.data
  if (!p || (!p.connected && p.events.length === 0)) return null
  const shipped = [...p.events].reverse().find((e) => e.kind === 'shipped')
  return (
    <div id="partner" className="scroll-mt-14">
      <Section title="Supplier on Atlas" description={p.connected ? `Connected with ${p.counterparty_name ?? 'your supplier'}.` : 'The connection with this supplier has ended.'}
        actions={p.connected && !p.sent && status === 'approved' && can('partner_message.send') && <Button onClick={() => send.mutate()} disabled={send.isPending}>Send to supplier</Button>}>
        {send.error && <p role="alert" className="text-sm text-destructive">{send.error.message}</p>}
        {!p.sent && p.connected && status !== 'approved' && <p className="text-sm text-muted-foreground">Once the order is approved you can send it to the supplier from here.</p>}
        {p.events.length > 0 && (
          <ol aria-label="Supplier timeline" className="divide-y rounded-card bg-card shadow-soft ring-1 ring-border/70 text-sm">
            {p.events.map((e, i) => { const x = describe(e); return (
              <li key={i} className="flex flex-wrap items-start justify-between gap-2 px-4 py-3">
                <span><span className="font-medium">{x.title}</span>{x.body && <span className="block text-muted-foreground">{x.body}</span>}
                  {x.link && <Link className="text-primary underline" to={x.link.to}>{x.link.label}</Link>}</span>
                <span className="text-muted-foreground">{formatDateTime(e.occurred_at)}</span>
              </li>) })}
          </ol>
        )}
        {shipped && ['approved', 'partially_received'].includes(status) && can('goods_receipt.write') && (
          <MessageStrip tone="info" title="The supplier says this order has shipped">
            <span className="block">Nothing is received until you record it. You can fill the receipt form from their ship notice and check it against what arrives.</span>
            <Button className="mt-2" variant="outline" onClick={() => { onSuggest((shipped.detail as Detail).lines ?? []); document.getElementById('receiving')?.scrollIntoView({ behavior: 'smooth' }) }}>Fill the receipt from the ship notice</Button>
          </MessageStrip>
        )}
      </Section>
    </div>
  )
}
