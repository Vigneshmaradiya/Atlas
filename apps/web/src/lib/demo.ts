import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'

/** Demo mode (ADR 0042): the number of days organisations and visitor accounts last, or null when this server is not a demo.
 * It comes from the public sign-up settings, so the sign-in page and the signed-in banner agree. */
export function useDemoDays(): number | null {
  const q = useQuery({
    queryKey: ['signup-config'],
    staleTime: 5 * 60_000,
    retry: false,
    queryFn: async () => (await api.GET('/signup/config')).data ?? null,
  })
  return q.data?.demo_days ?? null
}
