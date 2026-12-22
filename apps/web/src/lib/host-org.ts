import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'

export type HostOrg = { name: string; slug: string; has_logo: boolean }

/** The organisation whose address this page was opened on (`acme.example.com`), or null on the bare domain and unknown hosts.
 * The host only chooses which name and logo the sign-in page shows and narrows the sign-in lookup; it authorises nothing (ADR 0022). */
export function useHostOrg() {
  const q = useQuery({
    queryKey: ['host-org', window.location.host],
    staleTime: 5 * 60_000,
    retry: false,
    queryFn: async (): Promise<HostOrg | null> => {
      const { data } = await api.GET('/organisations/by-host', { params: { query: { host: window.location.host } } })
      return data ?? null
    },
  })
  return { org: q.data ?? null, loading: q.isPending }
}

export const logoUrl = (slug: string) => `/api/organisations/${encodeURIComponent(slug)}/logo`
