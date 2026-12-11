import createClient from 'openapi-fetch'
import { getAccessToken, refreshNative, getMode, sessionRejected } from '@/auth-client'
import type { paths } from './schema'

// Types come from contracts/openapi/atlas.json (generated from the Rust handlers).
export const api = createClient<paths>({ baseUrl: '/api' })

// A copy of each request as it was sent, so one rejected with 401 can be sent again with a renewed token.
const sent = new WeakMap<Request, Request>()
const retried = new WeakSet<Response>()

api.use({
  async onRequest({ request }) {
    const token = await getAccessToken()
    if (token) request.headers.set('Authorization', `Bearer ${token}`)
    sent.set(request, request.clone())
    return request
  },
  // The server no longer accepts this token. Native sign-in renews it once and repeats the call; if that does not
  // help (or in the redirect flow), the session is over: forget it and return to the signed-out front page.
  async onResponse({ request, response }) {
    if (response.status !== 401 || !request.headers.has('Authorization')) return response
    if (getMode() === 'native' && !retried.has(response)) {
      const original = sent.get(request)
      if (original && (await refreshNative())) {
        const token = await getAccessToken()
        const again = new Request(original)
        if (token) again.headers.set('Authorization', `Bearer ${token}`)
        const second = await fetch(again)
        retried.add(second)
        if (second.status !== 401) return second
        response = second
      }
    }
    await sessionRejected()
    return response
  },
})
