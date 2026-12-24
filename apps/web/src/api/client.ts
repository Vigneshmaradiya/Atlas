import createClient from 'openapi-fetch'
import { getAccessToken, refreshNative } from '@/auth-client'
import { netFetch } from './net'
import type { paths } from './schema'

// Types come from contracts/openapi/atlas.json (generated from the Rust handlers).
export const api = createClient<paths>({ baseUrl: '/api', fetch: netFetch })

// A copy of each request as it was sent, so one rejected with 401 can be sent again with a renewed token.
const sent = new WeakMap<Request, Request>()

api.use({
  async onRequest({ request }) {
    const token = await getAccessToken()
    if (token) request.headers.set('Authorization', `Bearer ${token}`)
    sent.set(request, request.clone())
    return request
  },
  // The server did not accept this token. Renew it once and send the call again, and return whatever that answers. The person
  // is signed out only when /auth/refresh itself says the session is over (refreshNative then clears it); a 401 from anything
  // else (a proxy, a rule, a restart) must never end a session.
  async onResponse({ request, response }) {
    if (response.status !== 401 || !request.headers.has('Authorization')) return response
    const original = sent.get(request)
    if (!original || !(await refreshNative())) return response
    const token = await getAccessToken()
    const again = new Request(original)
    if (token) again.headers.set('Authorization', `Bearer ${token}`)
    return netFetch(again)
  },
})
