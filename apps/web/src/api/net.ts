import { useSyncExternalStore } from 'react'
import { ApiFailure } from './call'

/** An answer that takes longer is given up on, with a plain message. Imports, exports and the assistant legitimately run long
 * (the server exempts them from its own timeout too), so they are not cut off here. */
export const TIMEOUT_MS = 30_000
const LONG_RUNNING = /^\/api\/(imports|exports|ai)(\/|$)/

// One shared flag for "the API cannot be reached" (offline, server down, a proxy answering 502/503/504 for it). The banner reads it, so a
// whole screen of failing calls shows one banner, not a toast each.
let unreachable = typeof navigator !== 'undefined' && navigator.onLine === false
const listeners = new Set<() => void>()
function setUnreachable(next: boolean) {
  if (next === unreachable) return
  unreachable = next
  listeners.forEach((l) => l())
}
export const useUnreachable = () => useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l) } }, () => unreachable)


/** `fetch` for every API call: gives up after `TIMEOUT_MS` for the answer to start, and turns "no answer" into an `ApiFailure` with
 * status 0 and a plain message. A manual controller rather than `AbortSignal.any/timeout`, which older browsers (iOS 16, Chrome < 116) lack. */
export async function netFetch(input: Request | string | URL, init?: RequestInit): Promise<Response> {
  const req = input instanceof Request ? input : new Request(input, init)
  const long = LONG_RUNNING.test(new URL(req.url, location.href).pathname)
  const ctl = new AbortController() // the caller's own cancellation (React Query cancels a stale request) is passed on to it
  if (req.signal.aborted) ctl.abort()
  else req.signal.addEventListener('abort', () => ctl.abort(), { once: true })
  let timedOut = false
  const timer = long ? undefined : setTimeout(() => { timedOut = true; ctl.abort() }, TIMEOUT_MS)
  try {
    const res = await fetch(req, { signal: ctl.signal })
    // A proxy in front of a dead API answers 502/503/504 without the request id header the API itself always sets.
    setUnreachable([502, 503, 504].includes(res.status) && !res.headers.has('x-request-id'))
    return res
  } catch (e) {
    if (timedOut) throw new ApiFailure(0, 'Atlas took too long to answer. Try again.', { code: 'timeout' })
    if (req.signal.aborted) throw e // the caller cancelled: not an outage
    setUnreachable(true)
    throw new ApiFailure(0, 'Atlas cannot be reached. Check your connection and try again.', { code: 'network' })
  } finally {
    clearTimeout(timer) // the answer has started: a slow body is not cut off
  }
}

/** Asks the API whether it is there; clears the banner when it is. True when it answered. */
export async function probe(): Promise<boolean> {
  try {
    const res = await netFetch('/api/livez')
    return res.ok
  } catch {
    return false
  }
}

if (typeof window !== 'undefined') {
  window.addEventListener('offline', () => setUnreachable(true))
  window.addEventListener('online', () => void probe())
}
