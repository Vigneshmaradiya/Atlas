import createClient from 'openapi-fetch'
import { userManager } from '@/auth-client'
import type { paths } from './schema'

// Types come from contracts/openapi/atlas.json (generated from the Rust handlers).
export const api = createClient<paths>({ baseUrl: '/api' })

api.use({
  async onRequest({ request }) {
    const user = await userManager.getUser()
    if (user && !user.expired) request.headers.set('Authorization', `Bearer ${user.access_token}`)
    return request
  },
  // The server no longer accepts this session (identity provider restarted, keys rotated, user removed): forget it
  // and return to the signed-out front page instead of leaving a stale token in the browser.
  async onResponse({ response }) {
    if (response.status === 401 && (await userManager.getUser())) {
      await userManager.removeUser()
      window.location.assign('/')
    }
    return response
  },
})
