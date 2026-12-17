import { useQueries, useQuery } from '@tanstack/react-query'
import { ApiFailure, ok } from '@/api/call'
import { api } from '@/api/client'
import type { SignPerson } from '@/components/print'
import { authedFetch } from '@/lib/branding'
import { formatDate } from '@/lib/format'

/**
 * The people to print under "Prepared by" and "Authorised by" on a purchase order: its creator and its approvers, with
 * their signature image when they have one. The API releases an image only for these people of this order (ADR 0060).
 */
export function usePurchaseOrderSigners(id: string) {
  const q = useQuery({ queryKey: ['purchase-order', id, 'signers'], queryFn: () => ok(api.GET('/purchase-orders/{id}/signers', { params: { path: { id } } })) })
  const all = q.data ? [q.data.prepared, ...q.data.authorised] : []
  const images = useQueries({
    queries: all.map((s) => ({
      queryKey: ['purchase-order', id, 'signature', s.user_id],
      enabled: s.has_signature,
      staleTime: 5 * 60_000,
      queryFn: async () => {
        const r = await authedFetch(`/purchase-orders/${id}/signers/${s.user_id}/signature`)
        if (!r.ok) throw new ApiFailure(r.status)
        return URL.createObjectURL(await r.blob())
      },
    })),
  })
  if (!q.data) return []
  const person = (i: number): SignPerson => ({ name: all[i].name, date: formatDate(all[i].at), image: all[i].has_signature ? images[i]?.data : undefined })
  return [
    { label: 'Prepared by', people: [person(0)] },
    { label: 'Authorised by', people: q.data.authorised.map((_, i) => person(i + 1)) },
  ]
}
