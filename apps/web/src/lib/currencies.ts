import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'
import { ok } from '@/api/call'

/** The ISO 4217 catalogue (global reference data, read by everyone). It only changes with a release, so it is fetched once. */
export function useCurrencies() {
  return useQuery({ queryKey: ['currencies'], staleTime: Infinity, queryFn: () => ok(api.GET('/currencies')) })
}

/** The base (ledger) currency of a company, or of the first company while none is chosen; undefined until the companies load. */
export function useBaseCurrency(companyId?: string): string | undefined {
  const companies = useQuery({ queryKey: ['companies'], queryFn: () => ok(api.GET('/companies')), staleTime: 60_000 })
  const list = companies.data ?? []
  return (companyId ? list.find((c) => c.id === companyId) : list[0])?.base_currency
}

const USED = 'atlas.currencies.used'

/** How often each currency was picked on this device; the most used come first in the list. */
export function usedCurrencies(): Record<string, number> {
  try { return JSON.parse(localStorage.getItem(USED) ?? '{}') as Record<string, number> } catch { return {} }
}
export function noteCurrencyUsed(code: string) {
  try { const u = usedCurrencies(); u[code] = (u[code] ?? 0) + 1; localStorage.setItem(USED, JSON.stringify(u)) } catch { /* private mode: the order just stays alphabetical */ }
}
