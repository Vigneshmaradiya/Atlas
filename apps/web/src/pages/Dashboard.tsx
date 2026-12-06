import { useQuery } from '@tanstack/react-query'
import { api } from '@/api/client'

export default function Dashboard() {
  const me = useQuery({
    queryKey: ['me'],
    queryFn: async () => {
      const { data, error, response } = await api.GET('/me')
      // An unreachable API gives an empty error body, so judge by status, not by `error` alone.
      if (!response.ok || !data) throw new Error(error?.error?.message ?? `Request failed (HTTP ${response.status})`)
      return data
    },
  })
  return (
    <div className="space-y-2">
      <h1 className="text-xl font-semibold">Dashboard</h1>
      {me.isPending && <p>Loading…</p>}
      {me.error && <p className="text-red-600">{me.error.message}</p>}
      {me.data && (
        <p className="text-sm text-neutral-600">
          Signed in as user <code>{me.data.user_id}</code> of tenant <code>{me.data.tenant_id}</code>.
        </p>
      )}
    </div>
  )
}
