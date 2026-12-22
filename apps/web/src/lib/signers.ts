import { useQueries, useQuery } from '@tanstack/react-query'
import { ApiFailure, ok } from '@/api/call'
import { api } from '@/api/client'
import type { Signature, SignPerson } from '@/components/print'
import { authedFetch } from '@/lib/branding'
import { formatDate } from '@/lib/format'

/** The documents whose print sheet shows who signed. The value is the document's own query key, so a change that refreshes the
 * document also refreshes its signers. */
const KEYS = {
  'purchase-order': 'purchase-order', requisition: 'requisition', 'supplier-invoice': 'supplier-invoice', 'customer-invoice': 'customer-invoice',
  quotation: 'quotation', 'sales-order': 'sales-order', journal: 'journal-entry', 'goods-receipt': 'goods-receipt', 'stock-transfer': 'stock-transfer', 'stock-count': 'stock-count',
} as const
export type SignerDoc = keyof typeof KEYS

/** What the record says the person did. */
export type SignAction = 'prepared' | 'approved' | 'posted' | 'reversed'

/** One signature line: who counts for it (by what they did) and what it is called. `optional` lines print only when someone signed. */
export type SignLine = { label: string; action: SignAction; optional?: boolean }

type Signer = { user_id: string; name: string; roles: string[]; action: string; at: string; has_signature: boolean }

/**
 * The signature lines of a printed document, from the real trail (the record's creator, approver, poster; for a purchase order
 * its approval steps), never a name anyone typed. A person's signature image comes along only when they have one; the API
 * releases it only for people who signed this very document. A line nobody has signed yet stays a blank line with its label,
 * so nothing implies an approval that has not happened. `ready` is true once names and images have loaded (printing waits for it).
 */
export function useDocumentSigners(kind: SignerDoc, id: string, lines: SignLine[]): { signatures: Signature[]; ready: boolean } {
  const base = [KEYS[kind], id]
  const po = kind === 'purchase-order'
  const q = useQuery({
    queryKey: [...base, 'signers'],
    queryFn: async (): Promise<Signer[]> => {
      if (po) {
        const s = await ok(api.GET('/purchase-orders/{id}/signers', { params: { path: { id } } }))
        return [{ ...s.prepared, action: 'prepared' }, ...s.authorised.map((a) => ({ ...a, action: 'approved' }))].map((p) => ({ roles: [], ...p }))
      }
      return (await ok(api.GET('/documents/{kind}/{id}/signers', { params: { path: { kind, id } } }))).signers
    },
  })
  const all = q.data ?? []
  const images = useQueries({
    queries: all.map((s) => ({
      queryKey: [...base, 'signature', s.user_id],
      enabled: s.has_signature,
      staleTime: 5 * 60_000,
      queryFn: async () => {
        const r = await authedFetch(po ? `/purchase-orders/${id}/signers/${s.user_id}/signature` : `/documents/${kind}/${id}/signers/${s.user_id}/signature`)
        if (!r.ok) throw new ApiFailure(r.status)
        return URL.createObjectURL(await r.blob())
      },
    })),
  })
  const person = (s: Signer, i: number): SignPerson => ({
    name: s.name, role: s.roles.join(', ') || undefined, date: formatDate(s.at), image: s.has_signature ? images[i]?.data : undefined,
  })
  const signatures = lines.flatMap((l): Signature[] => {
    const people = all.flatMap((s, i) => (s.action === l.action ? [person(s, i)] : []))
    if (people.length) return [{ label: l.label, people }]
    return l.optional ? [] : [l.label]
  })
  return { signatures, ready: !q.isPending && images.every((i) => !i.isPending || i.fetchStatus === 'idle') }
}

/** Signature lines for a purchase order: its creator, then those who approved it. */
export const PO_LINES: SignLine[] = [{ label: 'Prepared by', action: 'prepared' }, { label: 'Authorised by', action: 'approved' }]
