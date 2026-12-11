import { useQuery } from '@tanstack/react-query'
import { ok } from '@/api/call'
import { api } from '@/api/client'

/** The one call behind Home's figures; the Overview and every space landing page share its cache. */
export const useSummary = () => useQuery({ queryKey: ['home', 'summary'], queryFn: () => ok(api.GET('/home/summary')), staleTime: 30_000 })
export type Summary = NonNullable<ReturnType<typeof useSummary>['data']>
