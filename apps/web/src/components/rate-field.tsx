import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { formatRate } from '@/lib/format'

/**
 * The exchange rate of a document in a currency other than the company's base. Empty means "use the daily reference rate on the
 * document date" (shown as the placeholder); typing a number fixes it. Renders nothing when no conversion is needed.
 */
export function RateField({ currency, base, companyId, date, value, onChange, id = 'doc-rate' }: {
  currency: string
  base?: string
  companyId?: string
  date?: string
  value: string
  onChange: (v: string) => void
  id?: string
}) {
  const needed = !!base && !!currency && currency !== base
  const quote = useQuery({
    queryKey: ['rate', currency, base, date ?? 'today', companyId],
    enabled: needed,
    retry: false,
    queryFn: () => ok(api.GET('/currencies/rate', { params: { query: { from: currency, to: base!, date, company_id: companyId } } })),
  })
  if (!needed) return null
  return (
    <div className="space-y-1.5">
      <Label htmlFor={id}>Exchange rate (1 {currency} = ? {base})</Label>
      <Input id={id} inputMode="decimal" value={value} onChange={(e) => onChange(e.target.value)}
        placeholder={quote.data ? formatRate(quote.data.rate) : 'enter a rate'} />
      <p className="text-xs text-muted-foreground">
        {quote.data ? `Daily reference rate of ${quote.data.rate_date}; leave empty to use it.` : quote.isError ? 'No rate is stored for this pair yet: add one under Currencies, or enter it here.' : 'Looking up the rate...'}
      </p>
    </div>
  )
}
