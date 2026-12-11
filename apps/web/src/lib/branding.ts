import { useQuery } from '@tanstack/react-query'
import { ApiFailure, ok } from '@/api/call'
import { api } from '@/api/client'
import { userManager } from '@/auth-client'

/** The organisation's branding. Cached for the session; the Branding page invalidates it on save. */
export function useBranding() {
  return useQuery({ queryKey: ['branding'], queryFn: () => ok(api.GET('/branding')), staleTime: 5 * 60_000 })
}

/** A fetch with the bearer token, for the logo bytes (an <img> tag cannot send the header, and openapi-fetch parses JSON). */
export async function authedFetch(path: string, init: RequestInit = {}): Promise<Response> {
  const user = await userManager.getUser()
  const headers = new Headers(init.headers)
  if (user && !user.expired) headers.set('Authorization', `Bearer ${user.access_token}`)
  return fetch(`/api${path}`, { ...init, headers })
}

/** The logo as a blob address an <img> can show, or undefined when there is none. */
export function useLogoUrl() {
  const b = useBranding()
  const has = b.data?.has_logo ?? false
  const q = useQuery({
    queryKey: ['branding-logo', b.data?.logo_content_type],
    enabled: has,
    staleTime: Infinity,
    queryFn: async () => {
      const r = await authedFetch('/branding/logo')
      if (!r.ok) throw new ApiFailure(r.status)
      return URL.createObjectURL(await r.blob())
    },
  })
  return has ? q.data : undefined
}
