// The realistic-history seeder: set-up phases (people, calendar, finance, master data, opening stock). The 12 months of documents
// are made by simulate.mjs and the finishing touches by finale.mjs. Everything goes through the real API (never SQL), so numbers,
// audit rows and hash chains are made by Atlas itself. Dates are relative to today, so it works on any day.
import { PEOPLE, DEMO_PASSWORD, all, get, post, put, firstLogin, setToken, login, TODAY, addDays, rnd, money, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'
import * as D from './data.mjs'
import * as H from './history-data.mjs'

export const DAYS = Number(process.env.SEED_HISTORY_DAYS ?? 365)
export const START = addDays(TODAY, -DAYS)

const ymd = (d) => d.slice(0, 7)
export const monthStart = (d) => `${ymd(d)}-01`
export const monthEnd = (d) => new Date(Date.UTC(+d.slice(0, 4), +d.slice(5, 7), 0)).toISOString().slice(0, 10)
export const nextMonthStart = (d) => addDays(monthEnd(d), 1)

/** Reference rates: 1 USD / 1 EUR in INR, weekly, drifting gently upward with noise. `rateAt` is what the API will look up too. */
const RATES = { USD: [], EUR: [] }
export function makeRates() {
  let usd = 83.4, eur = 90.6
  const dates = new Set()
  for (let d = addDays(START, -10); d <= TODAY; d = addDays(d, 7)) dates.add(d)
  for (let d = monthEnd(addDays(START, -10)); d <= TODAY; d = monthEnd(addDays(d, 1))) dates.add(d) // every month-end, for the revaluation
  dates.add(TODAY)
  const out = []
  for (const d of [...dates].sort()) {
    usd += 0.09 + (rnd() - 0.5) * 0.55
    eur += 0.07 + (rnd() - 0.5) * 0.7
    RATES.USD.push([d, +usd.toFixed(4)]); RATES.EUR.push([d, +eur.toFixed(4)])
    out.push({ from_currency: 'USD', to_currency: 'INR', rate: usd.toFixed(4), rate_date: d }, { from_currency: 'EUR', to_currency: 'INR', rate: eur.toFixed(4), rate_date: d })
  }
  return out
}
export function rateAt(cur, date) {
  if (cur === 'INR') return 1
  let r = RATES[cur][0][1]
  for (const [d, v] of RATES[cur]) { if (d <= date) r = v; else break }
  return r
}

// ---------------------------------------------------------------- shared lookups
export async function load(ctx) {
  const [companies, roles, users, units, whs, products, customers, suppliers, ccs, taxes] = await Promise.all([
    get('alice', '/companies'), get('alice', '/roles'), all('alice', '/users'), get('alice', '/units'),
    get('alice', '/warehouses'), all('alice', '/products'), all('alice', '/customers'),
    all('alice', '/suppliers'), get('alice', '/cost-centres'), get('alice', '/tax/codes'),
  ])
  ctx.co = companies.find((c) => c.name === ctx.companyName) ?? companies[0]
  ctx.role = Object.fromEntries(roles.map((r) => [r.name, r.id]))
  ctx.userId = Object.fromEntries(users.map((u) => [u.email, u.id]))
  ctx.unit = Object.fromEntries(units.map((u) => [u.code, u.id]))
  ctx.wh = Object.fromEntries(whs.filter((w) => w.company_id === ctx.co.id).map((w) => [w.code, w]))
  ctx.prod = Object.fromEntries(products.map((p) => [p.sku, p]))
  ctx.cust = Object.fromEntries(customers.map((c) => [c.code, c]))
  ctx.sup = Object.fromEntries(suppliers.map((s) => [s.code, s]))
  ctx.cc = Object.fromEntries(ccs.map((c) => [c.code, c]))
  ctx.tax = Object.fromEntries(taxes.map((t) => [t.code, t]))
  ctx.acc = Object.fromEntries((await get('alice', `/accounts?company_id=${ctx.co.id}`)).map((a) => [a.code, a.id]))
}

// ---------------------------------------------------------------- a brand-new organisation (--fresh-tenant)
export async function signUp({ organisation, slug, adminName, email, company }) {
  const { BASE } = await import('./lib.mjs')
  const res = await fetch(`${BASE}/signup`, { method: 'POST', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ organisation, slug, admin_name: adminName, email, password: DEMO_PASSWORD }) })
  const body = await res.json().catch(() => ({}))
  if (res.status === 404) throw new Error('Sign-up is closed on this API. Restart it once with ATLAS_SIGNUP=open (see docs/development/local-setup.md, "Demo data"), then run this again.')
  if (res.status === 409) throw new Error(`${body?.error?.message ?? 'the address or the e-mail is taken'}: use another --slug.`)
  if (!res.ok) throw new Error(`sign-up refused (${res.status}): ${JSON.stringify(body?.error ?? body)}`)
  return { token: body.access_token, company, email }
}

export async function setUpOrganisation(who, token, name, pack) {
  setToken(who, token)
  await post(who, '/setup/apply', { organisation_name: name, country: 'IN', currency: 'INR', fiscal_year_start_month: 4, industry_pack: pack })
  // Cost centres and budgets belong to the controlling module, which the industry packs leave off.
  const mods = await get(who, '/modules')
  if (mods.some((m) => m.id === 'controlling' && !m.enabled)) await put(who, '/modules/controlling', { enabled: true })
}

/** Makes the people of a fresh tenant: alice (the sign-up administrator) and carol (a second administrator) stand in for the dev logins. */
export function retarget(slug) {
  delete PEOPLE.bob
  for (const [k, p] of Object.entries(PEOPLE)) {
    p.password = DEMO_PASSWORD
    p.email = k === 'alice' || k === 'carol' ? `${k}@${slug}.test` : p.email.replace('@acme.test', `@${slug}.test`)
  }
  PEOPLE.alice.name = 'Alice Fernandes'
  Object.assign(PEOPLE.carol, { name: "Carol D'Souza", role: 'admin' })
}

// ---------------------------------------------------------------- 1. people
export async function people(ctx) {
  for (const [who, p] of Object.entries(PEOPLE)) {
    if (!p.role || ctx.userId[p.email]) continue
    const made = await post('alice', '/users', { email: p.email, display_name: p.name, role_ids: [ctx.role[p.role]] })
    await firstLogin(who, made.temporary_password)
    ctx.userId[p.email] = made.user.id
    tick(`people (${p.role})`)
    log(`   ${p.name} <${p.email}> ${p.role}`)
  }
  await login('carol').catch(() => {})
}

// ---------------------------------------------------------------- 2. calendar: fiscal years, monthly periods, exchange rates
export async function calendar(ctx) {
  const co = ctx.co.id
  const years = new Map((await get('alice', `/fiscal-years?company_id=${co}`)).years.map((y) => [y.label, y]))
  const periods = new Set((await get('alice', `/fiscal-periods?company_id=${co}`)).map((p) => p.start_date))
  // From the month of the first document to the month after today (the revaluation reverses on the next day, invoices fall due ahead).
  for (let m = monthStart(addDays(START, -10)); m <= nextMonthStart(TODAY); m = nextMonthStart(m)) {
    if (periods.has(m)) continue
    const y = +m.slice(0, 4), mo = +m.slice(5, 7)
    const fy = mo >= 4 ? y : y - 1
    const label = `${fy}-${String((fy + 1) % 100).padStart(2, '0')}`
    if (!years.has(label)) {
      years.set(label, await post('alice', '/fiscal-years', { company_id: co, label, start_date: `${fy}-04-01`, end_date: `${fy + 1}-03-31` }))
      tick('fiscal years')
    }
    await post('alice', '/fiscal-periods', { company_id: co, name: ymd(m), start_date: m, end_date: monthEnd(m) })
    tick('fiscal periods')
  }
  if (!(await get('alice', '/currencies/rates?limit=1')).length) {
    for (const r of makeRates()) { await post('alice', '/currencies/rates', r); tick('exchange rates') }
  } else makeRates() // keep the local table for rateAt(); the stored rows of an earlier run stay
}

// ---------------------------------------------------------------- 3. finance configuration
export async function finance(ctx) {
  if (!Object.keys(ctx.acc).length) {
    await post('alice', '/accounts/template', { company_id: ctx.co.id }); tick('accounts (starter chart)', 13)
    await load(ctx)
  }
  for (const a of D.EXTRA_ACCOUNTS) {
    if (ctx.acc[a.code]) continue
    const made = await post('alice', '/accounts', { company_id: ctx.co.id, parent_id: ctx.acc[a.parent], code: a.code, name: a.name,
      account_type: a.type, postable: true, requires_cost_centre: !!a.cc })
    ctx.acc[a.code] = made.id; tick('accounts')
  }
  const a = ctx.acc
  await put('alice', '/finance/account-settings', { company_id: ctx.co.id, payable_account_id: a['2100'], grni_account_id: a['2150'],
    expense_account_id: a['5200'], bank_account_id: a['1100'], receivable_account_id: a['1200'], revenue_account_id: a['4100'],
    fx_gain_account_id: a['4300'], fx_loss_account_id: a['5900'] })
  await put('alice', '/finance/ap-settings', { match_tolerance_percent: '2' })
  const def = await get('alice', `/posting-rules/defaults?company_id=${ctx.co.id}`)
  await put('alice', '/posting-rules', { company_id: ctx.co.id, currency: 'INR',
    rules: def.rules.map((r) => ({ event_kind: r.event_kind, debit_account_id: r.debit_account_id ?? a['1300'], credit_account_id: r.credit_account_id ?? a['2150'] })) })
  tick('posting rules', def.rules.length)
  for (const t of D.TAX_CODES) {
    if (!ctx.tax[t.code]) { ctx.tax[t.code] = await post('alice', '/tax/codes', t); tick('tax codes') }
    await put('alice', `/tax/codes/${ctx.tax[t.code].id}/account`, { company_id: ctx.co.id, account_id: t.kind === 'output' ? a['2200'] : a['1400'] })
  }
  for (const c of D.COST_CENTRES) {
    if (ctx.cc[c.code]) continue
    ctx.cc[c.code] = await post('alice', '/cost-centres', { company_id: ctx.co.id, ...c }); tick('cost centres')
  }
}

// ---------------------------------------------------------------- 4. master data
export async function masters(ctx) {
  for (const f of C.CUSTOM_FIELDS) {
    const have = await get('alice', `/custom-fields?entity=${f.entity}`)
    if (!have.some((h) => h.key === f.key)) { await post('alice', '/custom-fields', { required: false, ...f }); tick('custom fields') }
  }
  for (const u of C.UNITS) if (!ctx.unit[u.code]) { ctx.unit[u.code] = (await post('priya', '/units', u)).id; tick('units') }
  for (const w of H.WAREHOUSES) {
    if (ctx.wh[w.code]) continue
    ctx.wh[w.code] = await post('arjun', '/warehouses', { company_id: ctx.co.id, ...w }); tick('warehouses')
  }
  for (const [sku, name, unit, category, , hsn] of C.PRODUCTS) {
    if (ctx.prod[sku]) continue
    ctx.prod[sku] = await post('priya', '/products', { sku, name, unit_id: ctx.unit[unit], extensions: { category, hsn_code: hsn } }); tick('products')
  }
  for (const [code, name, tier] of H.SUPPLIERS) {
    if (ctx.sup[code]) continue
    ctx.sup[code] = await post('priya', '/suppliers', { code, name, email: `sales@${H.slug(name)}.example`, extensions: { tier } }); tick('suppliers')
  }
  for (const [code, name, days, limit] of H.CUSTOMERS) {
    if (ctx.cust[code]) continue
    ctx.cust[code] = await post('kavya', '/customers', { code, name, email: `accounts@${H.slug(name)}.example`, payment_terms_days: days, credit_limit: limit }); tick('customers')
  }
}

export const costOf = (sku) => C.PRODUCTS.find((p) => p[0] === sku)[4]
export const unitOf = (sku) => C.PRODUCTS.find((p) => p[0] === sku)[2]
export const isFinished = (sku) => C.PRODUCTS.find((p) => p[0] === sku)[3] === 'Finished goods'
export const whOf = (sku) => (isFinished(sku) ? 'PUNE' : 'MAIN')

// ---------------------------------------------------------------- 5. opening stock: dated across the first weeks, with its take-on entry
export async function opening(ctx) {
  const rows = []
  let value = 0
  let n = 0
  for (const [sku, , unit, , cost] of C.PRODUCTS) {
    const q = Math.max(1, Math.round(H.nominalMonthly(cost, unit) * 1.4))
    rows.push({ warehouse_code: whOf(sku), product_sku: sku, quantity: String(q), unit_cost: String(cost), as_of: addDays(START, (n++ * 3) % 38) })
    value += q * cost
  }
  for (const [sku, q] of [['BRG-6204', 40], ['BRG-6305', 20], ['OIL-SEAL-35', 60], ['HEX-BOLT-M10', 600], ['CONTACTOR-25A', 8], ['GLOVES-PR', 30], ['HELMET', 10]]) {
    rows.push({ warehouse_code: 'BLR', product_sku: sku, quantity: String(q), unit_cost: String(costOf(sku)), as_of: addDays(START, 20 + (n++ % 12)) })
    value += q * costOf(sku)
  }
  const res = await post('alice', '/imports/opening-stock', { rows, skip_existing: true })
  if (!res.committed) throw new Error(`opening stock import refused: ${JSON.stringify(res.issues?.slice(0, 3))}`)
  tick('opening stock lines', rows.length)
  ctx.openingStock = rows
  ctx.openingValue = value
}

export const PHASES = [['people', people], ['calendar', calendar], ['finance', finance], ['masters', masters], ['opening', opening]]
export { money }
