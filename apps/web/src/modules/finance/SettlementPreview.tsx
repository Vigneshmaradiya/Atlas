import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { formatMoney, formatRate } from '@/lib/format'

type Props = {
  kind: 'payment' | 'receipt'
  companyId: string
  date: string
  allocations: { invoice_id: string; amount: string }[]
  /** Only foreign-currency invoices have a difference; for a base-currency one nothing is asked or shown. */
  foreign: boolean
}

/** What a payment or receipt of foreign-currency invoices would book: the invoice's rate against the rate on the date, and the exchange gain or loss. Writes nothing. */
export function SettlementPreview({ kind, companyId, date, allocations, foreign }: Props) {
  const spec = allocations.map((a) => `${a.invoice_id}:${a.amount}`).join(',')
  const q = useQuery({
    queryKey: ['settlement-preview', kind, companyId, date, spec], enabled: foreign && !!companyId && !!date && allocations.length > 0, retry: false,
    queryFn: () => ok(api.GET('/fx/settlement-preview', { params: { query: { kind, company_id: companyId, date, allocations: spec } } })),
  })
  if (!foreign || allocations.length === 0) return null
  if (q.error) return <p role="alert" className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">{q.error.message}</p>
  const s = q.data
  if (!s) return <p className="text-sm text-muted-foreground" aria-busy="true">Working out the exchange difference…</p>
  const diff = Number(s.difference)
  const rates = new Set(s.lines.map((l) => formatRate(l.booked_rate)))
  const booked = rates.size === 1 ? `Booked at ${[...rates][0]}` : 'Booked at several rates'
  const verb = kind === 'payment' ? 'paid' : 'received'
  const result = diff === 0 ? 'no exchange difference' : `exchange ${diff > 0 ? 'gain' : 'loss'} ${formatMoney(String(Math.abs(diff)), s.base_currency)}`
  return (
    <div role="status" aria-label="Exchange difference" className="space-y-2 rounded-lg bg-muted/50 px-3 py-2.5 text-sm ring-1 ring-border/60">
      <p className="font-medium">{booked}, {verb} at {formatRate(s.settlement_rate)}: {result}</p>
      <p className="text-xs text-muted-foreground">Rate of {s.rate_date}. In {s.base_currency}: booked {formatMoney(s.booked_total, s.base_currency)}, {verb} {formatMoney(s.settled_total, s.base_currency)}. Nothing is posted until the {kind} is posted.</p>
      {!s.accounts_configured && (
        <p className="text-xs text-warning">Posting will be refused until the exchange gain and loss accounts are set in <Link className="underline" to="/finance-settings">Finance settings</Link>.</p>
      )}
    </div>
  )
}
