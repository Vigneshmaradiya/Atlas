import { useQuery } from '@tanstack/react-query'
import { useMemo, type ReactNode } from 'react'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { MeContext, type MeState } from '@/shell/me'

export function MeProvider({ children }: { children: ReactNode }) {
  const q = useQuery({ queryKey: ['me'], queryFn: () => ok(api.GET('/me')), staleTime: 60_000 })
  const value = useMemo<MeState>(() => {
    const granted = new Set(q.data?.permissions ?? [])
    const on = new Set(q.data?.modules ?? [])
    return { me: q.data, loading: q.isPending, error: q.error ?? undefined, can: (p) => granted.has(p), hasModule: (id) => on.has(id) }
  }, [q.data, q.isPending, q.error])
  return <MeContext.Provider value={value}>{children}</MeContext.Provider>
}
