import createClient from 'openapi-fetch'
import { userManager } from '@/auth'
import type { paths } from './schema'

// Types come from contracts/openapi/atlas.json (generated from the Rust handlers).
export const api = createClient<paths>({ baseUrl: '/api' })

api.use({
  async onRequest({ request }) {
    const user = await userManager.getUser()
    if (user && !user.expired) request.headers.set('Authorization', `Bearer ${user.access_token}`)
    return request
  },
})
