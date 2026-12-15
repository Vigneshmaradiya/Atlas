// The seeding phases, in the order they depend on each other. Each phase is idempotent for master data (looks a record up by
// its code before making it) but documents are only ever added, so the marker in seed.mjs is what makes a whole run a no-op.
import { PEOPLE, all, api, get, post, put, patch, attempt, firstLogin, idem, TODAY, ago, ahead, addDays, daysBetween,
  rnd, between, pick, money, log, tick } from './lib.mjs'
import * as D from './data.mjs'
import * as C from './catalog.mjs'
import { procurement } from './procurement.mjs'
import { manufacturing, stockMoves } from './manufacturing.mjs'
import { salesKit } from './sales.mjs'
import { inventoryOps, stockHistory, admin, partner, company2, closePeriods, selfCheck } from './extras.mjs'

// ---------------------------------------------------------------- lookups shared by every phase
async function load(ctx) {
  const [companies, roles, users, units, whs, products, customers, suppliers, ccs, taxes] = await Promise.all([
    get('alice', '/companies'), get('alice', '/roles'), all('alice', '/users'), get('alice', '/units'),
    get('alice', '/warehouses'), all('alice', '/products'), all('alice', '/customers'),
    all('alice', '/suppliers'), get('alice', '/cost-centres'), get('alice', '/tax/codes'),
  ])
  ctx.co = companies.find((c) => c.name === D.COMPANY) ?? companies[0]
  ctx.co2 = companies.find((c) => c.name === D.COMPANY2)
  ctx.role = Object.fromEntries(roles.map((r) => [r.name, r.id]))
  ctx.userId = Object.fromEntries(users.map((u) => [u.email, u.id]))
  ctx.unit = Object.fromEntries(units.map((u) => [u.code, u.id]))
  ctx.wh = Object.fromEntries(whs.map((w) => [w.code, w]))
  ctx.prod = Object.fromEntries(products.map((p) => [p.sku, p]))
  ctx.cust = Object.fromEntries(customers.map((c) => [c.code, c]))
  ctx.sup = Object.fromEntries(suppliers.map((s) => [s.code, s]))
  ctx.cc = Object.fromEntries(ccs.map((c) => [c.code, c]))
  ctx.tax = Object.fromEntries(taxes.map((t) => [t.code, t]))
  const accs = await get('alice', `/accounts?company_id=${ctx.co.id}`)
  ctx.acc = Object.fromEntries(accs.map((a) => [a.code, a.id]))
}

// ---------------------------------------------------------------- 1. people
async function people(ctx) {
  for (const [who, p] of Object.entries(PEOPLE)) {
    if (!p.role || ctx.userId[p.email]) continue
    const made = await post('alice', '/users', { email: p.email, display_name: p.name, role_ids: [ctx.role[p.role]] })
    await firstLogin(who, made.temporary_password)
    ctx.userId[p.email] = made.user.id
    tick(`people (${p.role})`)
    log(`   ${p.name} <${p.email}> ${p.role}`)
  }
}

// ---------------------------------------------------------------- 2. calendar: fiscal years, periods, daily rates
async function calendar(ctx) {
  const have = (await get('alice', `/fiscal-years?company_id=${ctx.co.id}`)).years.map((y) => y.label)
  for (const y of D.FISCAL_YEARS) {
    if (have.includes(y.label)) continue
    await post('alice', '/fiscal-years', { company_id: ctx.co.id, ...y })
    tick('fiscal years')
  }
  const periods = new Set((await get('alice', `/fiscal-periods?company_id=${ctx.co.id}`)).map((p) => p.name))
  for (const p of D.monthlyPeriods('2025-12-01', '2026-12-01')) {
    if (periods.has(p.name)) continue
    await post('alice', '/fiscal-periods', { company_id: ctx.co.id, ...p })
    tick('fiscal periods')
  }
  const rates = await get('alice', '/currencies/rates?limit=1')
  if (!rates.length) {
    for (const r of D.weeklyRates()) { await post('alice', '/currencies/rates', r); tick('exchange rates') }
  }
}

// ---------------------------------------------------------------- 3. finance configuration
async function finance(ctx) {
  if (!Object.keys(ctx.acc).length) {
    await post('alice', '/accounts/template', { company_id: ctx.co.id })
    tick('accounts (starter chart)', 13)
    await load(ctx)
  }
  for (const a of D.EXTRA_ACCOUNTS) {
    if (ctx.acc[a.code]) continue
    const made = await post('alice', '/accounts', { company_id: ctx.co.id, parent_id: ctx.acc[a.parent], code: a.code, name: a.name,
      account_type: a.type, postable: true, requires_cost_centre: !!a.cc })
    ctx.acc[a.code] = made.id
    tick('accounts')
  }
  const a = ctx.acc
  await put('alice', '/finance/account-settings', { company_id: ctx.co.id, payable_account_id: a['2100'], grni_account_id: a['2150'],
    expense_account_id: a['5200'], bank_account_id: a['1100'], receivable_account_id: a['1200'], revenue_account_id: a['4100'] })
  await put('alice', '/finance/ap-settings', { match_tolerance_percent: '2' })
  const def = await get('alice', `/posting-rules/defaults?company_id=${ctx.co.id}`)
  await put('alice', '/posting-rules', { company_id: ctx.co.id, currency: 'INR',
    rules: def.rules.map((r) => ({ event_kind: r.event_kind, debit_account_id: r.debit_account_id ?? a['1300'], credit_account_id: r.credit_account_id ?? a['2150'] })) })
  tick('posting rules', def.rules.length)
  // tax codes (Indian GST rates as examples) and the account each posts to
  for (const t of D.TAX_CODES) {
    if (!ctx.tax[t.code]) { ctx.tax[t.code] = await post('alice', '/tax/codes', t); tick('tax codes') }
    await put('alice', `/tax/codes/${ctx.tax[t.code].id}/account`, { company_id: ctx.co.id, account_id: t.kind === 'output' ? a['2200'] : a['1400'] })
  }
  for (const c of D.COST_CENTRES) {
    if (ctx.cc[c.code]) continue
    ctx.cc[c.code] = await post('alice', '/cost-centres', { company_id: ctx.co.id, ...c })
    tick('cost centres')
  }
}

// ---------------------------------------------------------------- 4. master data and opening stock
async function masters(ctx) {
  for (const f of C.CUSTOM_FIELDS) {
    const have = await get('alice', `/custom-fields?entity=${f.entity}`)
    if (!have.some((h) => h.key === f.key)) { await post('alice', '/custom-fields', { required: false, ...f }); tick('custom fields') }
  }
  for (const u of C.UNITS) if (!ctx.unit[u.code]) { ctx.unit[u.code] = (await post('priya', '/units', u)).id; tick('units') }
  for (const w of C.WAREHOUSES) {
    if (ctx.wh[w.code]) continue
    ctx.wh[w.code] = await post('arjun', '/warehouses', { company_id: ctx.co.id, ...w }); tick('warehouses')
  }
  for (const [sku, name, unit, category, , hsn] of C.PRODUCTS) {
    if (ctx.prod[sku]) continue
    ctx.prod[sku] = await post('priya', '/products', { sku, name, unit_id: ctx.unit[unit], extensions: { category, hsn_code: hsn } })
    tick('products')
  }
  for (const [code, name, email, tier, gstin] of C.SUPPLIERS) {
    if (ctx.sup[code]) continue
    ctx.sup[code] = await post('priya', '/suppliers', { code, name, email, extensions: { tier, ...(gstin ? { gstin } : {}) } })
    tick('suppliers')
  }
  for (const [code, name, email, days, limit] of C.CUSTOMERS) {
    if (ctx.cust[code]) continue
    ctx.cust[code] = await post('kavya', '/customers', { code, name, email, payment_terms_days: days, credit_limit: limit })
    tick('customers')
  }
  // Opening stock: dated between December and March so the stock ledger has history. One 'opening' movement per product and warehouse.
  const rows = []
  let n = 0
  for (const [wh, items] of Object.entries(C.OPENING)) {
    for (const [sku, q] of Object.entries(items)) {
      const cost = C.PRODUCTS.find((p) => p[0] === sku)[4]
      rows.push({ warehouse_code: wh, product_sku: sku, quantity: String(q), unit_cost: String(cost), as_of: addDays('2025-12-02', (n++ * 7) % 110) })
    }
  }
  const res = await post('alice', '/imports/opening-stock', { rows, skip_existing: true })
  if (!res.committed) throw new Error(`opening stock import refused: ${JSON.stringify(res.issues?.slice(0, 3))}`)
  tick('opening stock lines', res.created ?? rows.length)
  // Reorder levels on the busiest SKUs of the main warehouse (the storekeeper's job).
  const main = ctx.wh.MAIN.id
  for (const [sku, level] of [['HEX-BOLT-M10', 1500], ['BRG-6204', 80], ['MS-SHEET-2MM', 800], ['CARTON-L', 120], ['MOTOR-1HP', 10], ['VFD-2.2KW', 4], ['PAINT-GREY', 60], ['GLOVES-PR', 60]]) {
    await put('arjun', '/reorder-levels', { warehouse_id: main, product_id: ctx.prod[sku].id, level: String(level) }); tick('reorder levels')
  }
}

// ---------------------------------------------------------------- 5. general ledger: take-on balances, a year of manual journals, budgets
// A journal entry is drafted by one person and posted by another (the system refuses the same person), and reversals are
// drafted by whoever asks for them and posted by someone else.
async function journal(ctx, { by, poster, date, memo, lines, currency = 'INR', post: doPost = true, reverseBy, reversePoster }) {
  const a = ctx.acc
  const body = { company_id: ctx.co.id, entry_date: date, currency, memo,
    lines: lines.map(([code, debit, credit, cc, description]) => ({ account_id: a[code], debit: money(debit), credit: money(credit),
      cost_centre_id: cc ? ctx.cc[cc].id : null, description: description ?? null })) }
  if (ctx.jeSeen.has(`${date}|${memo}`)) return null // a resumed run does not book the same entry twice
  const e = await post(by, '/journal-entries', body)
  tick('journal entries')
  if (doPost) { await post(poster, `/journal-entries/${e.header.id}/post`); tick('journal entries posted') }
  if (reverseBy) {
    const r = await post(reverseBy, `/journal-entries/${e.header.id}/reverse`, { reason: 'Booked in error, reversed' })
    await post(reversePoster, `/journal-entries/${r.header.id}/post`)
    tick('journal reversals')
  }
  return e
}

async function ledger(ctx) {
  ctx.jeSeen = new Set((await all('alice', `/journal-entries?company_id=${ctx.co.id}`)).map((e) => `${e.entry_date}|${e.memo}`))
  const stockValue = Object.values(C.OPENING).flatMap((w) => Object.entries(w)).reduce((s, [sku, q]) => s + q * C.PRODUCTS.find((p) => p[0] === sku)[4], 0)
  const bank = 18_500_000, plant = 22_500_000, deposits = 600_000, loan = 12_000_000
  const equity = bank + stockValue + plant + deposits - loan
  await journal(ctx, { by: 'meera', poster: 'nikhil', date: '2025-12-01', memo: 'Opening balances (take-on)', lines: [
    ['1100', bank, 0], ['1300', stockValue, 0, null, 'Stock at cost, as counted'], ['1500', plant, 0], ['1600', deposits, 0],
    ['2400', 0, loan], ['3100', 0, equity]] })
  let flip = 0
  const pair = () => (flip++ % 2 ? ['nikhil', 'meera'] : ['meera', 'nikhil'])
  const lastDay = (y, m) => Math.min(new Date(Date.UTC(y, m, 0)).getUTCDate(), 28)
  const months = [[2025, 12], ...Array.from({ length: 12 }, (_, k) => [2026, k + 1])]
  const iso = (y, m, d) => `${y}-${String(m).padStart(2, '0')}-${String(d).padStart(2, '0')}`
  for (const [i, [y, m]] of months.entries()) {
    const last = y === 2026 && m === 12
    const day = last ? 10 : lastDay(y, m)
    const salary = 1_900_000 + i * 22_000
    const split = [['PROD', 0.55], ['ADMIN', 0.2], ['SALES', 0.17], ['LOG', 0.08]]
    const lines = split.map(([cc, f]) => ['5300', Math.round(salary * f), 0, cc, `Payroll ${MONTH_NAMES[m - 1]} ${y}`])
    const [by, poster] = pair()
    if (last) await journal(ctx, { by, poster, date: iso(y, m, day), memo: `Salaries ${MONTH_NAMES[m - 1]} ${y}, accrued (payroll not yet paid)`, lines: [...lines, ['2300', 0, lines.reduce((s, l) => s + l[1], 0)]] })
    else await journal(ctx, { by, poster, date: iso(y, m, day), memo: `Salaries ${MONTH_NAMES[m - 1]} ${y}`, lines: [...lines, ['1100', 0, lines.reduce((s, l) => s + l[1], 0)]] })
    if (m % 3 === 0) { // quarterly rent, depreciation
      const [b2, p2] = pair()
      await journal(ctx, { by: b2, poster: p2, date: iso(y, m, 5), memo: 'Factory and office rent, quarter', lines: [['5400', 540_000, 0, 'ADMIN'], ['5400', 360_000, 0, 'LOG'], ['1100', 0, 900_000]] })
      const [b3, p3] = pair()
      await journal(ctx, { by: b3, poster: p3, date: iso(y, m, last ? 12 : 27), memo: 'Depreciation, plant and machinery', lines: [['5700', 468_750, 0], ['1500', 0, 468_750]] })
    }
    if (m % 2 === 0 && !last) {
      const [b, p] = pair()
      await journal(ctx, { by: b, poster: p, date: iso(y, m, 14), memo: 'Electricity and water, bi-monthly', lines: [['5600', 184_000 + i * 3_100, 0, 'PROD'], ['5600', 46_000, 0, 'ADMIN'], ['1100', 0, 230_000 + i * 3_100]] })
    }
  }
  await journal(ctx, { by: 'meera', poster: 'carol', date: '2026-03-31', memo: 'Term loan interest, quarter', lines: [['5800', 301_500, 0], ['1100', 0, 301_500]] })
  await journal(ctx, { by: 'nikhil', poster: 'carol', date: '2026-06-30', memo: 'Term loan interest, quarter', lines: [['5800', 296_000, 0], ['1100', 0, 296_000]] })
  await journal(ctx, { by: 'alice', poster: 'carol', date: '2026-09-30', memo: 'Term loan interest, quarter', lines: [['5800', 290_250, 0], ['1100', 0, 290_250]] })
  for (const [d, memo, amt] of [['2026-02-18', 'Trade fair stall and travel, Hannover', 412_000], ['2026-05-20', 'Dealer meet, Coimbatore', 186_500], ['2026-08-08', 'Customer visit travel', 94_200]])
    await journal(ctx, { by: 'meera', poster: 'nikhil', date: d, memo, lines: [['5950', amt, 0, 'SALES'], ['1100', 0, amt]] })
  // Entries posted and then reversed (the correction is a reversal, never a delete)
  await journal(ctx, { by: 'nikhil', poster: 'meera', date: '2026-06-12', memo: 'Electricity June (duplicate booking)', lines: [['5600', 198_000, 0, 'PROD'], ['1100', 0, 198_000]], reverseBy: 'meera', reversePoster: 'nikhil' })
  await journal(ctx, { by: 'meera', poster: 'nikhil', date: '2026-07-22', memo: 'Marketing campaign accrual (wrong cost centre)', lines: [['5950', 275_000, 0, 'ADMIN'], ['1100', 0, 275_000]], reverseBy: 'nikhil', reversePoster: 'meera' })
  await journal(ctx, { by: 'meera', poster: 'carol', date: '2026-10-05', memo: 'Freight accrual (shipment cancelled)', lines: [['5500', 61_800, 0], ['2300', 0, 61_800]], reverseBy: 'nikhil', reversePoster: 'carol' })
  // A foreign-currency entry: amounts in USD, the ledger converts at the day's rate
  await journal(ctx, { by: 'meera', poster: 'nikhil', date: '2026-09-10', currency: 'USD', memo: 'Trade fair registration paid in USD', lines: [['5950', 2_400, 0, 'SALES'], ['1100', 0, 2_400]] })
  // Drafts waiting for someone to post them
  await journal(ctx, { by: 'meera', date: ago(3), post: false, memo: 'Year-end bonus provision (draft)', lines: [['5300', 650_000, 0, 'PROD'], ['2300', 0, 650_000]] })
  await journal(ctx, { by: 'nikhil', date: ago(2), post: false, memo: 'Audit fee accrual (draft)', lines: [['5950', 120_000, 0, 'ADMIN'], ['2300', 0, 120_000]] })
  await journal(ctx, { by: 'meera', date: ago(1), post: false, memo: 'Insurance premium (draft)', lines: [['5400', 84_000, 0, 'ADMIN'], ['1100', 0, 84_000]] })

  // Budgets for 2026 per cost centre (calendar year), plus a revised version for Sales
  const have = await get('meera', '/budgets?fiscal_year=2026')
  if ((have.items ?? have).length) return
  const budget = (cc, lines, note) => post('meera', '/budgets', { company_id: ctx.co.id, cost_centre_id: ctx.cc[cc].id, fiscal_year: 2026, currency: 'INR', note,
    lines: lines.map(([code, amount]) => ({ account_id: ctx.acc[code], amount: String(amount) })) })
  await budget('PROD', [['5300', 14_300_000], ['5600', 2_600_000]], 'Annual budget approved by management')
  await budget('ADMIN', [['5300', 5_100_000], ['5400', 2_160_000], ['5600', 620_000], ['5950', 400_000]], 'Annual budget')
  await budget('SALES', [['5300', 3_900_000], ['5950', 900_000]], 'Annual budget')
  await budget('SALES', [['5300', 4_100_000], ['5950', 1_150_000]], 'Revised in July after the dealer programme was approved')
  await budget('LOG', [['5300', 1_900_000], ['5400', 1_440_000], ['5500', 600_000]], 'Annual budget')
  tick('budgets', 5)
}
// Month-end summary postings for the business that does not go through order documents (dealer and counter sales, spares, service
// contracts) and the matching direct costs, so the profit and loss and the balance sheet have twelve months of revenue and expense.
async function trading(ctx) {
  ctx.jeSeen = new Set((await all('alice', `/journal-entries?company_id=${ctx.co.id}`)).map((e) => `${e.entry_date}|${e.memo}`))
  const sales = [5.0, 5.2, 4.9, 6.4, 5.3, 5.5, 5.8, 5.6, 5.9, 6.1, 6.6, 6.9, 3.5] // millions of rupees, Dec 2025 .. Dec 2026 (to the 14th)
  const months = [[2025, 12], ...Array.from({ length: 12 }, (_, k) => [2026, k + 1])]
  for (const [i, [y, m]] of months.entries()) {
    const day = y === 2026 && m === 12 ? 14 : Math.min(new Date(Date.UTC(y, m, 0)).getUTCDate(), 28)
    const date = `${y}-${String(m).padStart(2, '0')}-${String(day).padStart(2, '0')}`
    const label = `${MONTH_NAMES[m - 1]} ${y}`
    const rev = Math.round(sales[i] * 1_120_000 / 1000) * 1000
    const cogs = Math.round(rev * (0.43 + (i % 3) * 0.01) / 1000) * 1000
    const service = 180_000 + (i * 17_000) % 90_000
    const freight = Math.round(rev * 0.022 / 100) * 100
    const [a, b] = i % 2 ? ['nikhil', 'meera'] : ['meera', 'nikhil']
    await journal(ctx, { by: a, poster: b, date, memo: `Dealer and counter sales, ${label} (month-end summary)`, lines: [['1100', rev, 0], ['4100', 0, rev]] })
    await journal(ctx, { by: b, poster: a, date, memo: `Service contracts and spares, ${label}`, lines: [['1100', service, 0], ['4200', 0, service]] })
    await journal(ctx, { by: a, poster: b, date, memo: `Direct materials and job work consumed, ${label}`, lines: [['5100', cogs, 0], ['1100', 0, cogs]] })
    await journal(ctx, { by: b, poster: a, date, memo: `Outward freight, ${label}`, lines: [['5500', freight, 0], ['1100', 0, freight]] })
  }
}
const MONTH_NAMES = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']

export const PHASES = [
  ['people', people], ['calendar', calendar], ['finance', finance], ['masters', masters], ['ledger', ledger], ['requisitions', (c) => procurement(c).requisitions()],
  ['orders', (c) => procurement(c).orders()], ['workflow', (c) => procurement(c).workflow()], ['manufacturing', manufacturing], ['stockmoves', stockMoves], ['trading', trading],
  ['quotations', (c) => salesKit(c).quotations()], ['sales', (c) => salesKit(c).orders()],
  ['inventory', inventoryOps], ['stockhistory', stockHistory], ['admin', admin], ['partner', partner], ['company2', company2], ['close', closePeriods],
].map(([n, f]) => [n, async (ctx) => { await load(ctx); await f(ctx) }])

export { selfCheck }
