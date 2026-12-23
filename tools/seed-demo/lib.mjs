// Shared plumbing for the demo seeder: a paced, authenticated client for the running API, dates, a seeded random generator.
// Plain fetch, no dependency. Every write goes through the real endpoints, so the system itself makes the legal numbers,
// audit rows and ledger hash chain. Any 4xx/5xx other than a 429 stops the run with the reason (no silent skips).

export const BASE = process.env.ATLAS_API ?? 'http://localhost:3000'
export const DEMO_PASSWORD = 'Demo-Atlas-2026' // the new people made by the seeder sign in with this (dev only)
const PACE_MS = Number(process.env.SEED_PACE_MS ?? 25) // ~40 requests/s, far under the API's 6000 per minute per tenant

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

export class ApiError extends Error {
  constructor(who, method, path, status, body) {
    super(`${who} ${method} ${path} -> ${status} ${JSON.stringify(body?.error ?? body)}`)
    this.status = status
    this.body = body
  }
}

// Everybody the seeder can act as. alice and carol exist already; the rest are created in the "people" phase.
export const PEOPLE = {
  alice: { email: 'alice@acme.test', password: 'alice-dev' },
  carol: { email: 'carol@acme.test', password: 'carol-dev' },
  bob: { email: 'bob@globex.test', password: 'bob-dev' }, // the other organisation (Globex), a viewer
  priya: { email: 'priya.nair@acme.test', name: 'Priya Nair', role: 'buyer' },
  rahul: { email: 'rahul.menon@acme.test', name: 'Rahul Menon', role: 'approver' },
  meera: { email: 'meera.iyer@acme.test', name: 'Meera Iyer', role: 'accountant' },
  nikhil: { email: 'nikhil.bose@acme.test', name: 'Nikhil Bose', role: 'accountant' },
  arjun: { email: 'arjun.das@acme.test', name: 'Arjun Das', role: 'storekeeper' },
  kavya: { email: 'kavya.shetty@acme.test', name: 'Kavya Shetty', role: 'sales_clerk' },
  divya: { email: 'divya.kapoor@acme.test', name: 'Divya Kapoor', role: 'production_planner' },
  sanjay: { email: 'sanjay.rao@acme.test', name: 'Sanjay Rao', role: 'viewer' },
}
for (const p of Object.values(PEOPLE)) p.password ??= DEMO_PASSWORD

const tokens = {}
export const setToken = (who, token) => { tokens[who] = token }
let requests = 0
export const requestCount = () => requests

async function raw(method, path, { token, body, headers } = {}) {
  await sleep(PACE_MS)
  requests++
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(BASE + path, {
      method,
      headers: {
        ...(token ? { authorization: `Bearer ${token}` } : {}),
        ...(body === undefined ? {} : { 'content-type': 'application/json' }),
        ...headers,
      },
      body: body === undefined ? undefined : JSON.stringify(body),
    })
    if (res.status === 429 && attempt === 0) {
      await sleep(Math.min(Number(res.headers.get('retry-after') ?? 5), 30) * 1000)
      continue
    }
    const text = await res.text()
    let json = null
    try { json = text ? JSON.parse(text) : null } catch { json = text }
    return { status: res.status, ok: res.ok, json }
  }
}

export async function login(who, newPassword) {
  const p = PEOPLE[who]
  const first = await raw('POST', '/auth/login', { body: { email: p.email, password: p.password } })
  if (first.ok) return (tokens[who] = first.json.access_token)
  throw new ApiError(who, 'POST', '/auth/login', first.status, first.json)
}

/** Calls the API as `who`. Returns the parsed body. Throws ApiError on any non-2xx (the caller prints it and stops). */
export async function api(who, method, path, body, headers) {
  tokens[who] ??= await login(who)
  let r = await raw(method, path, { token: tokens[who], body, headers })
  if (r.status === 401) {
    tokens[who] = await login(who)
    r = await raw(method, path, { token: tokens[who], body, headers })
  }
  if (!r.ok) throw new ApiError(who, method, path, r.status, r.json)
  return r.json
}

/** Same, but returns {status, json} instead of throwing, for the few places where a refusal is the expected demo outcome. */
export async function attempt(who, method, path, body, headers) {
  try { return { status: 200, json: await api(who, method, path, body, headers) } } catch (e) {
    if (e instanceof ApiError) return { status: e.status, json: e.body }
    throw e
  }
}

export const get = (who, path) => api(who, 'GET', path)
export const post = (who, path, body, headers) => api(who, 'POST', path, body ?? undefined, headers)
export const put = (who, path, body) => api(who, 'PUT', path, body)
export const patch = (who, path, body) => api(who, 'PATCH', path, body)

// First sign-in of a person the seeder created: the temporary password must be replaced (the login call takes the new one).
export async function firstLogin(who, temporary) {
  const p = PEOPLE[who]
  const r = await raw('POST', '/auth/login', { body: { email: p.email, password: temporary, new_password: p.password } })
  if (!r.ok) throw new ApiError(who, 'POST', '/auth/login', r.status, r.json)
  tokens[who] = r.json.access_token
}

export const idem = () => ({ 'idempotency-key': crypto.randomUUID() })

// ---- dates (UTC, ISO yyyy-mm-dd) ----
const NOW = new Date()
export const TODAY = NOW.toISOString().slice(0, 10)
export const ago = (days) => new Date(NOW.getTime() - days * 86400000).toISOString().slice(0, 10)
export const ahead = (days) => ago(-days)
export const addDays = (iso, days) => new Date(Date.parse(iso) + days * 86400000).toISOString().slice(0, 10)
export const daysBetween = (a, b) => Math.round((Date.parse(b) - Date.parse(a)) / 86400000)

// ---- deterministic randomness, so two machines seed the same shapes ----
let state = 20261215
export function rnd() {
  state = (state + 0x6d2b79f5) | 0
  let t = Math.imul(state ^ (state >>> 15), 1 | state)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
export const between = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1))
export const pick = (arr) => arr[Math.floor(rnd() * arr.length)]
export const money = (n) => (Math.round(n * 100) / 100).toFixed(2)
export const qty = (n) => String(n)

/** Every item of a paged list ({items,total}); the API caps a page at 200. */
export async function all(who, path) {
  const out = []
  for (let offset = 0; ; offset += 200) {
    const page = await get(who, `${path}${path.includes('?') ? '&' : '?'}limit=200&offset=${offset}`)
    out.push(...page.items)
    if (out.length >= page.total || !page.items.length) return out
  }
}

export const log = (...a) => console.log(...a)
export const counts = {}
export const tick = (k, n = 1) => { counts[k] = (counts[k] ?? 0) + n }
