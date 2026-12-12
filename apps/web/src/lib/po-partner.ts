import { useQuery } from '@tanstack/react-query'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { formatDate } from '@/lib/format'
import { useMe } from '@/shell/me'

export type Partner = components['schemas']['PoPartner']
export type Event = Partner['events'][number]
/** Quantities the supplier says shipped, by purchase order line number. */
export type ShipSuggestion = { line_no: number; quantity: string }[]

export type Detail = {
  lines?: { line_no: number; quantity: string; date?: string | null }[]
  reason?: string | null
  ship_date?: string
  expected_arrival?: string | null
  reference?: string | null
  invoice_id?: string
  invoice_number?: string
}

export const usePoPartner = (id: string) => {
  const { can } = useMe()
  return useQuery({ queryKey: ['purchase-order', id, 'partner'], enabled: can('partner.read'), queryFn: () => ok(api.GET('/purchase-orders/{id}/partner', { params: { path: { id } } })) })
}

/** One line of plain words for the order's header: what the supplier last told us. */
export function partnerSummary(p: Partner | undefined): string | undefined {
  const last = p?.events.at(-1)
  if (!last) return undefined
  const on = formatDate(last.occurred_at)
  return { sent: `Sent to supplier on ${on}`, confirmed: `Confirmed by supplier on ${on}`, rejected: `Rejected by supplier on ${on}`, shipped: `Shipped by supplier on ${on}`, invoiced: `Supplier invoice received on ${on}` }[last.kind]
}

