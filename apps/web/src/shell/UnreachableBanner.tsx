import { useQueryClient } from '@tanstack/react-query'
import { WifiOff } from 'lucide-react'
import { useState } from 'react'
import { probe, useUnreachable } from '@/api/net'
import { Button } from '@/components/ui/button'

/** In the page flow (like DemoBanner), so it never covers the top bar. Mounted by the app shell and by the signed-out pages.
 * One banner for "Atlas cannot be reached", whatever number of calls failed. Retry asks the API; once it answers, the screen's data is loaded again. */
export function UnreachableBanner() {
  const down = useUnreachable()
  const qc = useQueryClient()
  const [trying, setTrying] = useState(false)
  if (!down) return null
  const retry = async () => {
    setTrying(true)
    if (await probe()) void qc.refetchQueries({ type: 'active' })
    setTrying(false)
  }
  return (
    <div role="alert" className="flex shrink-0 flex-wrap items-center justify-center gap-x-3 gap-y-1 border-b border-destructive/30 bg-destructive-soft px-4 py-2 text-sm font-medium text-destructive">
      <WifiOff className="size-4 shrink-0" aria-hidden />
      <span>Atlas cannot be reached. Check your connection.</span>
      <Button size="sm" variant="outline" onClick={() => void retry()} disabled={trying}>{trying ? 'Trying…' : 'Retry'}</Button>
    </div>
  )
}
