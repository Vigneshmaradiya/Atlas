import { useQueries } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import type { RelatedDoc } from '@/components/related-documents'
import { useMe } from '@/shell/me'

/** The journal entries stock documents produced (ADR 0041), as links for `RelatedDocuments`. Empty when posting is off or the user cannot read finance. */
export function useStockJournalDocs(sourceType: 'goods_receipt' | 'delivery' | 'production_completion' | 'stock_count', ids: string[]): RelatedDoc[] {
  const enabled = useMe().can('finance.read')
  const results = useQueries({
    queries: ids.map((id) => ({
      queryKey: ['stock-journals', sourceType, id],
      enabled,
      queryFn: () => ok(api.GET('/stock-documents/{source_type}/{id}/journals', { params: { path: { source_type: sourceType, id } } })),
    })),
  })
  return results.flatMap((r) => r.data ?? []).map((j) => ({
    kind: j.direction === 'reversal' ? 'Journal entry (reversal)' : 'Journal entry',
    label: j.number,
    to: `/journal-entries/${j.journal_entry_id}`,
  }))
}
