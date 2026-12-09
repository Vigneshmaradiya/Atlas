import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api } from '@/api/client'
import { done, ok } from '@/api/call'

/** What a view remembers. Today: which columns are hidden. The server stores it as opaque JSON (ADR 0026). */
export type ViewState = { hidden: string[] }
export type View = { id: string; name: string; state: ViewState; local?: boolean }

// Browser copy: the fallback when the server is unreachable, and where views made before they moved to the server live.
const storeKey = (grid: string) => `atlas-views:${grid}`
const readLocal = (grid: string): { name: string; state: ViewState }[] => {
  try { const v = JSON.parse(localStorage.getItem(storeKey(grid)) ?? '[]'); return Array.isArray(v) ? v : [] } catch { return [] }
}
const writeLocal = (grid: string, list: { name: string; state: ViewState }[]) => {
  try { if (list.length) localStorage.setItem(storeKey(grid), JSON.stringify(list)); else localStorage.removeItem(storeKey(grid)) } catch { /* private mode: nothing to keep */ }
}
const asState = (s: unknown): ViewState => ({ hidden: Array.isArray((s as ViewState)?.hidden) ? (s as ViewState).hidden : [] })

/** The signed-in person's saved views for one list. Server first; browser storage when the server cannot be reached. */
export function useSavedViews(grid: string) {
  const qc = useQueryClient()
  const key = ['saved-views', grid]
  const local = (): View[] => readLocal(grid).map((v) => ({ id: `local:${v.name}`, name: v.name, state: asState(v.state), local: true }))
  const views = useQuery({
    queryKey: key,
    retry: false,
    queryFn: async (): Promise<View[]> => {
      try {
        const server = await ok(api.GET('/saved-views', { params: { query: { grid_key: grid } } }))
        // One-time move: browser-only views go up to the server, then the browser copy is dropped.
        const pending = readLocal(grid).filter((l) => !server.some((s) => s.name === l.name))
        const moved = await Promise.all(pending.map((l) => ok(api.PUT('/saved-views', { body: { grid_key: grid, name: l.name, state: l.state } })).catch(() => null)))
        if (moved.every(Boolean)) writeLocal(grid, [])
        return [...server, ...moved.filter((m) => m !== null)].map((v) => ({ id: v.id, name: v.name, state: asState(v.state) })).sort((a, b) => a.name.localeCompare(b.name))
      } catch { return local() }
    },
  })
  const refresh = () => qc.invalidateQueries({ queryKey: key })
  const save = useMutation({
    mutationFn: async ({ name, state }: { name: string; state: ViewState }) => {
      try { await ok(api.PUT('/saved-views', { body: { grid_key: grid, name, state } })) } catch {
        writeLocal(grid, [...readLocal(grid).filter((v) => v.name !== name), { name, state }]) // server unreachable: keep it in this browser
      }
    },
    onSuccess: refresh,
  })
  const remove = useMutation({
    mutationFn: async (v: View) => {
      if (v.local) writeLocal(grid, readLocal(grid).filter((l) => l.name !== v.name))
      else await done(api.DELETE('/saved-views/{id}', { params: { path: { id: v.id } } }))
    },
    onSuccess: refresh,
  })
  return { views: views.data ?? [], save, remove }
}
