// After the year is simulated: month-end revaluation, budgets, quotations, requisitions, approvals waiting for the administrators,
// Incoming orders from a connected partner organisation, reorder levels (a few under), saved reports, drafts, closing of the old
// periods, and a self-check that also measures the things the history is meant to fix (one-day spikes, aging spread).
import { PEOPLE, DEMO_PASSWORD, all, get, post, put, patch, attempt, ago, ahead, addDays, daysBetween, TODAY, between, rnd, money, firstLogin, setToken, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'
import * as H from './history-data.mjs'
import { signUp, setUpOrganisation, monthStart, monthEnd, costOf, unitOf, whOf, isFinished } from './history.mjs'

export async function revaluation(ctx) {
  const asOf = addDays(monthStart(TODAY), -1) // the last month-end
  const r = await attempt('alice', 'POST', '/fx/revaluation', { company_id: ctx.co.id, as_of: asOf })
  if (r.status === 200 || r.status === 201) { tick('month-end revaluation'); log(`   revalued foreign-currency invoices as of ${asOf}`) }
  else log(`   month-end revaluation as of ${asOf} not posted: ${r.status} ${r.json?.error?.message}`)
}

export async function budgets(ctx) {
  const year = +TODAY.slice(0, 4)
  if ((await get('meera', `/budgets?fiscal_year=${year}`)).length) return
  const budget = (cc, lines, note) => post('meera', '/budgets', { company_id: ctx.co.id, cost_centre_id: ctx.cc[cc].id, fiscal_year: year, currency: 'INR', note,
    lines: lines.map(([code, amount]) => ({ account_id: ctx.acc[code], amount: String(amount) })) })
  // Some lines run over (administration salaries, travel), most run a little under: the report colours both.
  await budget('PROD', [['5300', 7_100_000], ['5600', 2_700_000]], 'Annual budget approved by management')
  await budget('ADMIN', [['5300', 2_150_000], ['5400', 2_160_000], ['5600', 620_000], ['5950', 400_000]], 'Annual budget')
  await budget('SALES', [['5300', 1_900_000], ['5950', 900_000]], 'Annual budget')
  await budget('SALES', [['5300', 2_050_000], ['5950', 1_150_000]], 'Revised mid-year after the dealer programme was approved')
  await budget('LOG', [['5300', 1_050_000], ['5400', 1_440_000], ['5500', 2_400_000]], 'Annual budget')
  tick('budgets', 5)
}

const priceFor = (sku) => money(costOf(sku) * 1.0)

export async function requisitionsAndQuotes(ctx) {
  await put('alice', '/requisition-approval-policy', { currency: 'INR', min_amount: '250000' })
  const lines = (skus) => skus.map((s) => ({ product_id: ctx.prod[s].id, quantity: String(Math.max(2, Math.round(H.nominalMonthly(costOf(s), unitOf(s)) * 0.4))) }))
  const req = async (skus, reason, estimate, by = 'priya') => { tick('requisitions'); return post(by, '/purchase-requisitions', { warehouse_id: ctx.wh[whOf(skus[0])].id, reason, estimated_amount: estimate, needed_by: ahead(between(7, 30)), lines: lines(skus) }) }
  await req(['GLOVES-PR', 'HELMET'], 'Safety stock for the new shift', '24000')
  await req(['CUT-DISC-4', 'DRILL-10'], 'Workshop consumables, next quarter', '31000')
  for (const [skus, reason, est] of [[['BRG-6204', 'OIL-SEAL-35'], 'Bearings for the pump line', '82000'], [['MOTOR-1HP'], 'Motors for the fan order', '186000'], [['MOTOR-3HP', 'VFD-2.2KW'], 'Large panel order: motors and drives', '540000']]) {
    const r = await req(skus, reason, est); await post('priya', `/purchase-requisitions/${r.id}/submit`)
  }
  const ok = await req(['CARTON-L', 'STRAP-ROLL'], 'Packaging for the year-end dispatches', '66000'); await post('priya', `/purchase-requisitions/${ok.id}/submit`); await post('rahul', `/purchase-requisitions/${ok.id}/approve`)
  const rej = await req(['LED-PANEL-40W'], 'Showroom lighting upgrade, not budgeted', '38000'); await post('priya', `/purchase-requisitions/${rej.id}/submit`)
  await post('rahul', `/purchase-requisitions/${rej.id}/reject`, { reason: 'Not in this year\'s budget' }); tick('requisitions rejected')
  // quotations in every status
  const custs = H.CUSTOMERS.filter((c) => c[4] === 'INR')
  const plan = ['draft', 'draft', 'sent', 'sent', 'sent', 'accepted', 'accepted', 'expired', 'expired', 'rejected']
  for (const [i, st] of plan.entries()) {
    const sku = H.FINISHED[i % H.FINISHED.length]
    const q = await post('kavya', '/quotations', { customer_id: ctx.cust[custs[(i * 3) % custs.length][0]].id, warehouse_id: ctx.wh.PUNE.id, currency: 'INR', valid_until: ahead(st === 'draft' ? 20 : 30),
      notes: 'Delivery ex-works, 2 weeks', lines: [{ product_id: ctx.prod[sku].id, quantity: String(1 + (i % 3)), unit_price: money(H.PRICES[sku]), tax_code_id: ctx.tax['GST18-OUT'].id }] })
    tick('quotations')
    const id = q.id ?? q.header?.id
    if (st === 'draft') continue
    await post('kavya', `/quotations/${id}/send`)
    if (st === 'accepted') await post('kavya', `/quotations/${id}/accept`)
    if (st === 'expired') await post('kavya', `/quotations/${id}/expire`)
    if (st === 'rejected') await post('kavya', `/quotations/${id}/reject`)
  }
}

// A two-step approval workflow, and orders waiting in it: the administrators (alice, carol) see them as their work.
export async function pendingApprovals(ctx) {
  const roles = ctx.role
  await put('alice', '/workflows/purchase_order', { steps: [
    { approver_kind: 'role', role_id: roles.admin, mode: 'any', name: 'Purchasing approval' },
    { approver_kind: 'role', role_id: roles.approver, mode: 'any', min_amount: '400000', currency: 'INR', name: 'Finance review (from 4,00,000)' }] })
  tick('workflows')
  const mk = async (sup, skus, qty, daysBack, note) => {
    const s = H.SUPPLIERS.find((x) => x[0] === sup)
    return post('priya', '/purchase-orders', { supplier_id: ctx.sup[sup].id, warehouse_id: ctx.wh[whOf(skus[0])].id, currency: 'INR', order_date: ago(daysBack), expected_date: ahead(between(8, 20)), notes: note,
      lines: skus.map((sku) => ({ product_id: ctx.prod[sku].id, quantity: String(qty[sku]), unit_price: priceFor(sku), tax_code_id: ctx.tax['GST18-IN'].id })) })
  }
  const a = await mk('SUP-CARDAMOM', ['CARTON-L', 'CARTON-S'], { 'CARTON-L': 600, 'CARTON-S': 800 }, 2, 'Year-end packaging')
  const b = await mk('SUP-GRANITE', ['MS-SHEET-2MM'], { 'MS-SHEET-2MM': 1500 }, 1, 'Sheet for the January pump batch')
  const c = await mk('SUP-VELLORE', ['MOTOR-3HP'], { 'MOTOR-3HP': 40 }, 3, 'Motors for the Emberly Cement pumps')
  const d = await mk('SUP-SPARROWHAWK', ['VFD-2.2KW', 'CONTACTOR-25A'], { 'VFD-2.2KW': 50, 'CONTACTOR-25A': 120 }, 1, 'Drives for the panel backlog')
  await mk('SUP-REDFERN', ['GLOVES-PR', 'HELMET'], { 'GLOVES-PR': 400, 'HELMET': 60 }, 0, 'Safety stock')
  tick('purchase orders (awaiting approval)', 5)
  const wf = (po, who, comment) => post(who, `/workflows/purchase_order/${po.id ?? po.header.id}/decide`, { decision: 'approve', comment })
  await wf(a, 'carol', 'Within budget')
  await wf(c, 'carol', 'Specification checked') // the finance review (from 4,00,000) is still waiting for the approver
  await wf(d, 'alice', 'Price is in line with the last order')
  void b
  // journals waiting for a second person to post them
  const je = (by, date, memo, lines) => post(by, '/journal-entries', { company_id: ctx.co.id, entry_date: date, currency: 'INR', memo, lines: lines.map(([code, dr, cr, cc]) => ({ account_id: ctx.acc[code], debit: money(dr), credit: money(cr), cost_centre_id: cc ? ctx.cc[cc].id : null })) })
  await je('meera', ago(3), 'Year-end bonus provision (draft)', [['5300', 250_000, 0, 'PROD'], ['2300', 0, 250_000]])
  await je('nikhil', ago(2), 'Audit fee accrual (draft)', [['5950', 120_000, 0, 'ADMIN'], ['2300', 0, 120_000]])
  tick('journal entries (drafts)', 2)
}

// Reorder levels: about three weeks of demand for everything, and a few items deliberately under it (the low-stock list is not empty).
export async function reorderLevels(ctx) {
  const low = new Set(['PUMP-3HP', 'BRG-NU208', 'VFD-2.2KW', 'CARTON-S', 'WELD-ROD-315', 'PAINT-GREY'])
  for (const [sku, , unit, , cost] of C.PRODUCTS) {
    const wh = whOf(sku)
    const have = ctx.sim.stock.get(`${wh}|${sku}`) ?? 0
    const level = low.has(sku) ? Math.ceil(have * 1.7 + 3) : Math.max(2, Math.floor(Math.min(have * 0.6, H.nominalMonthly(cost, unit) * 0.7)))
    await put('arjun', '/reorder-levels', { warehouse_id: ctx.wh[wh].id, product_id: ctx.prod[sku].id, level: String(level) }); tick('reorder levels')
  }
}

export async function admin(ctx) {
  await put('alice', '/branding', { legal_name: ctx.co.name, address_lines: ['Plot 42, Phase II, MIDC Bhosari', 'Pune 411026', 'Maharashtra, India'], tax_number: '27AABCA4321D1Z7',
    footer_text: 'Thank you for your business. Payment terms as stated on the invoice.', accent_colour: '#0e6b66', show_logo_in_shell: false,
    doc_texts: { customer_invoice: 'Goods once sold will not be taken back. Interest at 18% per annum on overdue amounts.', purchase_order: 'Supply against this order implies acceptance of our standard terms of purchase.' } })
  tick('branding')
  const ds = await get('alice', '/reports/datasets')
  const wanted = ['PO spend by supplier', 'Receivables aging buckets', 'Journal lines by account']
  const have = new Set((await get('alice', '/saved-reports')).map((x) => x.name))
  for (const ex of ds.examples.filter((e) => wanted.includes(e.name))) {
    if (have.has(ex.name)) continue
    const rep = await post('alice', '/saved-reports', { name: ex.name, chart_type: ex.chart_type, definition: ex.definition, shared: true }); tick('saved reports')
    await put('alice', `/saved-reports/${rep.id}/pin`); await put('carol', `/saved-reports/${rep.id}/pin`)
  }
  for (const [url, d, events] of [['https://hooks.example.com/atlas-staging', 'Staging receiver (disabled)', ['goods_receipt.posted']]]) {
    const h = await post('alice', '/webhook-endpoints', { url, description: d, event_types: events }); await patch('alice', `/webhook-endpoints/${h.id ?? h.endpoint?.id}`, { active: false }); tick('webhook endpoints (disabled)')
  }
}

// ---------------------------------------------------------------- Incoming orders: a second organisation buys from this one
export async function partner(ctx) {
  const slug = ctx.slug ?? 'demo'
  const gslug = `globex-${slug}`.slice(0, 40)
  const adminEmail = `purchasing@${gslug}.test`
  const s = await signUp({ organisation: H.GLOBEX.name, slug: gslug, adminName: 'Gita Venkatesh', email: adminEmail, company: H.GLOBEX.name })
  PEOPLE.gadmin = { email: adminEmail, password: DEMO_PASSWORD }
  PEOPLE.gbuyer = { email: `buyer@${gslug}.test`, password: DEMO_PASSWORD, name: 'Gaurav Menon' }
  await setUpOrganisation('gadmin', s.token, H.GLOBEX.name, 'trading')
  const roles = Object.fromEntries((await get('gadmin', '/roles')).map((r) => [r.name, r.id]))
  const made = await post('gadmin', '/users', { email: PEOPLE.gbuyer.email, display_name: PEOPLE.gbuyer.name, role_ids: [roles.admin] })
  await firstLogin('gbuyer', made.temporary_password)
  tick('partner organisation (Globex)')
  const gco = (await get('gadmin', '/companies'))[0]
  const gwh = (await get('gadmin', '/warehouses'))[0]
  const gunit = (await get('gadmin', '/units')).find((u) => u.code === 'PCS').id
  const prods = {}
  for (const sku of H.GLOBEX_SKUS) prods[sku] = await post('gbuyer', '/products', { sku, name: C.PRODUCTS.find((p) => p[0] === sku)[1], unit_id: gunit })
  const sup = await post('gbuyer', '/suppliers', { code: 'SUP-LARKSPUR', name: ctx.co.name, email: `orders@${H.slug(ctx.co.name)}.example` })
  const inv = await post('gadmin', '/partners/invitations', { kind: 'supplier', party_id: sup.id, email: `orders@${H.slug(ctx.co.name)}.example` })
  const token = new URL(inv.path, "http://x").searchParams.get('token')
  await post('alice', '/partner/accept', { token })
  tick('partner connections')
  // Globex orders: spread over ten weeks, approved by the other administrator and sent. Acme sees them under Incoming orders.
  const orders = [
    [70, ['PUMP-1HP', 'PUMP-3HP'], [20, 8]], [57, ['FAN-IND-24'], [12]], [49, ['PANEL-CTRL-A', 'CONTACTOR-25A'], [6, 40]], [38, ['GEARBOX-RS40', 'BRG-6305'], [10, 60]],
    [27, ['ROLLER-60'], [150]], [19, ['PUMP-1HP', 'FAN-IND-24'], [15, 8]], [11, ['PANEL-CTRL-A'], [9]], [6, ['PUMP-3HP', 'GEARBOX-RS40'], [6, 5]], [2, ['ROLLER-60', 'BRG-6305'], [80, 40]],
  ]
  for (const [back, skus, qtys] of orders) {
    const po = await post('gbuyer', '/purchase-orders', { supplier_id: sup.id, warehouse_id: gwh.id, currency: 'INR', order_date: ago(back), expected_date: ahead(Math.max(3, 21 - back / 4 | 0)),
      lines: skus.map((sku, i) => ({ product_id: prods[sku].id, quantity: String(qtys[i]), unit_price: money((H.PRICES[sku] ?? costOf(sku) * 1.4) * 0.92) })) })
    await post('gadmin', `/purchase-orders/${po.id ?? po.header.id}/approve`)
    await post('gbuyer', `/purchase-orders/${po.id ?? po.header.id}/send-to-supplier`)
    tick('incoming orders sent')
  }
  const inc = (await get('alice', '/incoming-orders')).sort((x, y) => x.buyer_po_number.localeCompare(y.buyer_po_number))
  log(`   Incoming orders now: ${inc.length}`)
  const confirmAll = async (o, factor = 1) => {
    const full = await get('alice', `/incoming-orders/${o.id}`)
    await post('alice', `/incoming-orders/${o.id}/confirm`, { lines: full.lines.map((l) => ({ line_no: l.line_no, quantity: money(Math.floor(Number(l.quantity) * factor) || 1).replace(/\.00$/, ''), date: ahead(between(4, 12)) })) })
  }
  // the oldest ones went all the way through; the middle ones are confirmed or shipped; the newest still wait for an answer
  const [o1, o2, o3, o4, o5, o6] = inc
  if (o1) { await confirmAll(o1); await post('alice', `/incoming-orders/${o1.id}/ship`, { ship_date: ago(40), expected_arrival: ago(36), reference: 'Blue Dart 7734021' })
    await post('alice', `/incoming-orders/${o1.id}/invoice`, { invoice_number: 'GLX/INV/001', invoice_date: ago(38), due_date: ago(8) }); tick('incoming orders invoiced') }
  if (o2) { await confirmAll(o2); await post('alice', `/incoming-orders/${o2.id}/ship`, { ship_date: ago(28), expected_arrival: ago(24), reference: 'DTDC 5521990' }); tick('incoming orders shipped') }
  if (o3) { await confirmAll(o3, 0.75); tick('incoming orders confirmed') }
  if (o4) { await confirmAll(o4); tick('incoming orders confirmed') }
  if (o5) { await post('alice', `/incoming-orders/${o5.id}/reject`, { reason: 'Cannot meet the requested date; please reorder in January' }); tick('incoming orders rejected') }
  void o6
}

// ---------------------------------------------------------------- close the old periods, then check the result
export async function closePeriods(ctx) {
  const cut = monthStart(addDays(TODAY, -125))
  const periods = (await get('alice', `/fiscal-periods?company_id=${ctx.co.id}`)).filter((p) => p.status === 'open' && p.end_date < cut).sort((a, b) => a.start_date.localeCompare(b.start_date))
  for (const p of periods) { await post('alice', `/fiscal-periods/${p.id}/close`); tick('fiscal periods closed') }
  log(`   closed ${periods.length} period(s) older than ${cut}`)
}

export async function selfCheck(ctx) {
  const problems = []
  const num = await get('alice', '/audit/numbering/status')
  if (!num.ok) problems.push(`numbering audit: ${JSON.stringify(num.series.filter((s) => !s.ok)).slice(0, 300)}`)
  for (const c of await post('alice', '/audit/chain/verify')) if (!c.last_verified?.ok) problems.push(`hash chain ${c.chain} did not verify`)
  const tb = await get('alice', `/trial-balance?company_id=${ctx.co.id}&from=${addDays(TODAY, -800)}&to=${addDays(TODAY, 60)}`)
  for (const t of tb.totals ?? []) if (Number(t.debit) !== Number(t.credit)) problems.push(`trial balance ${t.currency}: debit ${t.debit} is not credit ${t.credit}`)
  // The chart on Home counts movements per day over the last 14 days of the latest 200: no single day may dominate.
  const moves = (await get('alice', '/stock/movements?limit=200')).items
  const perDay = {}
  for (const m of moves) { const d = m.created_at.slice(0, 10); if (daysBetween(d, TODAY) < 14) perDay[d] = (perDay[d] ?? 0) + 1 }
  const counts = Object.values(perDay).sort((a, b) => a - b)
  const median = counts[Math.floor(counts.length / 2)] ?? 0
  const today = perDay[TODAY] ?? 0
  log(`   stock movements per day (last 14 days): ${Object.entries(perDay).sort().map(([d, n]) => `${d.slice(5)}=${n}`).join(' ')}`)
  if (today > Math.max(2 * median, 12)) problems.push(`one-day spike: ${today} movements today against a median of ${median}`)
  const ap = await get('alice', `/ap/aging?company_id=${ctx.co.id}`)
  const ar = await get('alice', `/ar/aging?company_id=${ctx.co.id}`)
  const spread = (r) => { const b = {}; for (const i of r.items) b[i.bucket] = (b[i.bucket] ?? 0) + 1; return JSON.stringify(b) }
  log(`   payables aging (open invoices by bucket): ${spread(ap)}\n   receivables aging: ${spread(ar)}`)
  if (new Set(ap.items.map((i) => i.bucket)).size < 4) problems.push('payables aging does not spread over the buckets')
  if (problems.length) throw new Error(`self-check failed: ${problems.join('; ')}`)
  log('   self-check passed: no numbering gaps, chains verify, trial balance balances, no one-day spike, aging spread')
}
