// Stock counts and reservations, administration (branding, saved views and reports, webhooks, roles, invitations), the
// partner-network invitation to Globex, a second company, and the closing self-check.
import { all, get, post, put, patch, attempt, ago, ahead, between, money, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'

export async function inventoryOps(ctx) {
  // ---- stock counts: one posted with differences, one open and half counted, one cancelled
  const open = (wh, ids, reason) => post('arjun', '/stock-counts', { warehouse_id: ctx.wh[wh].id, product_ids: ids?.map((s) => ctx.prod[s].id), reason })
  const idOf = (r) => r.id ?? r.header?.id ?? r.count?.id
  const linesOf = (r) => r.lines ?? []
  const c1 = await open('BLR', ['BRG-6204', 'OIL-SEAL-35', 'CONTACTOR-25A', 'SWITCH-IP65', 'GLOVES-PR', 'HELMET'], 'Quarterly cycle count, spares store')
  tick('stock counts')
  const full1 = await get('arjun', `/stock-counts/${idOf(c1)}`)
  const diff = { 'OIL-SEAL-35': -3, 'HELMET': 2, 'GLOVES-PR': -1 } // the books and the shelf disagree on three lines
  await put('arjun', `/stock-counts/${idOf(c1)}`, { counts: linesOf(full1).map((l) => ({ line_id: l.id, counted_quantity: String(Number(l.expected_quantity) + (diff[l.sku] ?? 0)) })) })
  await post('rahul', `/stock-counts/${idOf(c1)}/post`); tick('stock counts posted')
  const c2 = await open('PUNE', ['PUMP-1HP', 'PUMP-3HP', 'FAN-IND-24', 'GEARBOX-RS40'], 'Year-end count in progress')
  tick('stock counts')
  const full2 = await get('arjun', `/stock-counts/${idOf(c2)}`)
  await put('arjun', `/stock-counts/${idOf(c2)}`, { counts: linesOf(full2).slice(0, 2).map((l) => ({ line_id: l.id, counted_quantity: l.expected_quantity })) })
  const c3 = await open('MAIN', ['HEX-BOLT-M10', 'SS-SCREW-M4'], 'Opened by mistake')
  tick('stock counts'); await post('arjun', `/stock-counts/${idOf(c3)}/cancel`)
  const c4 = await open('MAIN', ['MOTOR-1HP', 'MOTOR-3HP', 'VFD-2.2KW'], 'Electrical stores count')
  tick('stock counts')
  const full4 = await get('arjun', `/stock-counts/${idOf(c4)}`)
  await put('arjun', `/stock-counts/${idOf(c4)}`, { counts: linesOf(full4).map((l) => ({ line_id: l.id, counted_quantity: String(Number(l.expected_quantity) - (l.sku === 'VFD-2.2KW' ? 1 : 0)) })) })
  await post('carol', `/stock-counts/${idOf(c4)}/post`); tick('stock counts posted')

  // ---- reservations: active, fulfilled and released
  const reserve = async (sku, q, ref, wh = 'MAIN') => { tick('stock reservations'); return post('arjun', '/stock-reservations', { warehouse_id: ctx.wh[wh].id, product_id: ctx.prod[sku].id, quantity: String(q), reference: ref, needed_by: ahead(between(3, 20)) }) }
  await reserve('MOTOR-1HP', 4, 'Fan order, Metro Cement')
  await reserve('BRG-6204', 20, 'Pump batch PRD-000008')
  await reserve('CARTON-L', 60, 'December dispatches')
  const f = await reserve('GLOVES-PR', 12, 'Shop-floor issue, week 50')
  await post('arjun', `/stock-reservations/${idOf(f)}/fulfil`); tick('stock reservations fulfilled')
  const r = await reserve('PAINT-GREY', 30, 'Painting job cancelled')
  await post('arjun', `/stock-reservations/${idOf(r)}/release`); tick('stock reservations released')
}

// Goods receipts, deliveries and transfers cannot be back-dated through the API, but a dated opening-stock movement can. Fill the
// last 90 days with weekday openings for product and warehouse pairs that have none yet (a new product line stocked at Pune or
// Bengaluru, a fresh bin at Main), and book the matching take-on entry so the inventory account still agrees with stock value.
export async function stockHistory(ctx) {
  const have = new Set((await all('alice', '/stock/balances')).map((r) => `${r.warehouse_code}|${r.sku}`))
  const rows = []
  let value = 0
  let n = 0
  const weekday = (offset) => { let d = new Date(Date.parse(ago(offset))); while ([0, 6].includes(d.getUTCDay())) d = new Date(d.getTime() - 86400000); return d.toISOString().slice(0, 10) }
  for (const wh of ['PUNE', 'BLR', 'MAIN']) {
    for (const [sku, , , cat, cost] of C.PRODUCTS) {
      if (have.has(`${wh}|${sku}`) || cat === 'Finished goods') continue
      const q = cost > 1000 ? between(2, 6) : cost > 100 ? between(10, 60) : between(80, 600)
      rows.push({ warehouse_code: wh, product_sku: sku, quantity: String(q), unit_cost: String(cost), as_of: weekday(2 + ((n++ * 7) % 88)) })
      value += q * cost
    }
  }
  if (!rows.length) return
  const res = await post('alice', '/imports/opening-stock', { rows, skip_existing: true })
  if (!res.committed) throw new Error(`stock history import refused: ${JSON.stringify(res.issues?.slice(0, 3))}`)
  tick('dated stock movements (last 90 days)', rows.length)
  const date = ago(1)
  const e = await post('meera', '/journal-entries', { company_id: ctx.co.id, entry_date: date, currency: 'INR', memo: 'Take-on of stock added at Pune, Bengaluru and Main bins',
    lines: [{ account_id: ctx.acc['1300'], debit: money(value), credit: '0' }, { account_id: ctx.acc['3100'], debit: '0', credit: money(value) }] })
  await post('nikhil', `/journal-entries/${e.header.id}/post`); tick('journal entries')
}

export async function admin(ctx) {
  await put('alice', '/branding', { legal_name: ctx.co.name, address_lines: ['Plot 42, Phase II, MIDC Bhosari', 'Pune 411026', 'Maharashtra, India'], tax_number: '27AABCA4321D1Z7',
    footer_text: 'Thank you for your business. Payment terms as stated on the invoice.', accent_colour: '#0e6b66', show_logo_in_shell: false,
    doc_texts: { customer_invoice: 'Goods once sold will not be taken back. Interest at 18% per annum on overdue amounts.', purchase_order: 'Supply against this order implies acceptance of our standard terms of purchase.' } })
  tick('branding')
  for (const [who, grid, hidden] of [['carol', 'customers', ['email']], ['carol', 'journal-entries', ['created_at']], ['alice', 'suppliers', ['phone']], ['alice', 'products', ['active']], ['carol', 'customer-invoices', ['due_date']]]) {
    await put(who, '/saved-views', { grid_key: grid, name: `${who === 'carol' ? 'Finance' : 'Buying'} view`, state: { hidden } }); tick('saved views')
  }
  const ds = await get('alice', '/reports/datasets')
  const wanted = ['PO spend by supplier', 'Receivables aging buckets', 'Production orders by status', 'Journal lines by account']
  const have = new Set((await get('alice', '/saved-reports')).map((x) => x.name))
  for (const ex of ds.examples.filter((e) => wanted.includes(e.name))) {
    if (have.has(ex.name)) continue
    const rep = await post('alice', '/saved-reports', { name: ex.name, chart_type: ex.chart_type, definition: ex.definition, shared: true }); tick('saved reports')
    await put('alice', `/saved-reports/${rep.id}/pin`); await put('carol', `/saved-reports/${rep.id}/pin`)
  }
  for (const [url, d, events] of [['https://hooks.example.com/atlas-staging', 'Staging receiver (disabled)', ['goods_receipt.posted']], ['https://erp-sync.example.net/inbound', 'Warehouse scanner sync (disabled)', ['goods_receipt.posted', 'goods_receipt.reversed']]]) {
    const h = await post('alice', '/webhook-endpoints', { url, description: d, event_types: events }); await patch('alice', `/webhook-endpoints/${h.id ?? h.endpoint?.id}`, { active: false }); tick('webhook endpoints (disabled)')
  }
  const perms = (await get('alice', '/roles')).find((r) => r.name === 'storekeeper').permissions.filter((p) => !p.startsWith('goods_receipt.reverse'))
  const have2 = (await get('alice', '/roles')).some((r) => r.name === 'Plant supervisor')
  if (!have2) { await post('alice', '/roles', { name: 'Plant supervisor', permissions: perms }); tick('custom roles') }
  const pending = await get('alice', '/invitations')
  if (!pending.some((i) => i.email === 'ananya.pillai@acme.test')) { await post('alice', '/invitations', { email: 'ananya.pillai@acme.test', role_id: ctx.role.buyer }); tick('invitations') }
  await put('alice', `/tax/exemptions/customer/${ctx.cust['C-UNITY'].id}`, { exempt: true, reason: 'Charitable hospital, certificate on file' }); tick('tax exemptions')
}

export async function partner(ctx) {
  const links = await get('alice', '/partners/links')
  const globex = ctx.cust['C-GLOBEX']
  if (links.some((l) => l.party_id === globex.id)) { log('   Globex is already invited'); return }
  const inv = await post('alice', '/partners/invitations', { kind: 'customer', party_id: globex.id, email: 'bob@globex.test' })
  tick('partner invitations')
  const me = await attempt('bob', 'GET', '/me')
  const canAccept = me.status === 200 && me.json.permissions?.includes('partner.write')
  log(`   invitation to Globex created. ${canAccept ? '' : 'Globex has no user with partner.write (bob is a viewer), so it stays pending; Incoming orders stay empty.'}`)
  if (canAccept) {
    const r = await post('bob', '/partner/accept', { token: new URL(inv.link ?? inv.accept_url ?? 'http://x/?token=' + inv.token).searchParams.get('token') })
    tick('partner connections'); log(`   Globex accepted: ${JSON.stringify(r).slice(0, 80)}`)
  }
}

// A second company with its own chart, fiscal year and a handful of US-dollar entries (export entity, finance only).
// The finance pages open on the first company by name, and a company cannot be renamed, so this one is named to sort AFTER the
// main company ("Acme Manufacturing ..."): the pages keep opening on the main one.
export async function company2(ctx) {
  const NAME = 'Acme Overseas Exports Inc'
  let co = (await get('alice', '/companies')).find((c) => c.name === NAME)
  if (!co) { co = await post('alice', '/companies', { name: NAME }); tick('companies') }
  if (co.base_currency !== 'USD') await put('alice', `/companies/${co.id}/base-currency`, { currency: 'USD' })
  if (!(await get('alice', `/accounts?company_id=${co.id}`)).length) { await post('alice', '/accounts/template', { company_id: co.id }); tick('accounts (second company)', 13) }
  const acc = Object.fromEntries((await get('alice', `/accounts?company_id=${co.id}`)).map((a) => [a.code, a.id]))
  if (!(await get('alice', `/fiscal-years?company_id=${co.id}`)).years.length) {
    await post('alice', '/fiscal-years', { company_id: co.id, label: '2026', start_date: '2026-01-01', end_date: '2026-12-31' }); tick('fiscal years')
    for (const p of (await import('./data.mjs')).monthlyPeriods('2026-01-01', '2026-12-01')) { await post('alice', '/fiscal-periods', { company_id: co.id, ...p }); tick('fiscal periods') }
  }
  if (!(await get('arjun', '/warehouses')).some((w) => w.code === 'EXP')) { await post('arjun', '/warehouses', { company_id: co.id, code: 'EXP', name: 'Export packing house' }); tick('warehouses') }
  const entries = (await all('alice', `/journal-entries?company_id=${co.id}`)).length
  if (entries) return
  const je = async (date, memo, lines, [by, poster] = ['meera', 'nikhil']) => {
    const e = await post(by, '/journal-entries', { company_id: co.id, entry_date: date, currency: 'USD', memo, lines: lines.map(([c, d, cr]) => ({ account_id: acc[c], debit: money(d), credit: money(cr) })) })
    await post(poster, `/journal-entries/${e.header.id}/post`); tick('journal entries (second company)')
  }
  await je('2026-01-05', 'Share capital received', [['1100', 250000, 0], ['3100', 0, 250000]])
  for (const [i, d] of ['2026-02-27', '2026-03-31', '2026-04-30', '2026-05-29', '2026-06-30', '2026-07-31', '2026-08-31', '2026-09-30', '2026-10-30', '2026-11-30'].entries()) {
    const sales = 38000 + i * 3100 + (i % 3) * 1700
    await je(d, `Export sales, ${d.slice(0, 7)}`, [['1100', sales, 0], ['4100', 0, sales]], i % 2 ? ['nikhil', 'meera'] : ['meera', 'nikhil'])
    await je(d, `Operating costs, ${d.slice(0, 7)}`, [['5200', Math.round(sales * 0.58), 0], ['1100', 0, Math.round(sales * 0.58)]], i % 2 ? ['meera', 'nikhil'] : ['nikhil', 'meera'])
  }
}

// The oldest three periods are closed at the end (nothing more can be posted into them).
export async function closePeriods(ctx) {
  const periods = (await get('alice', `/fiscal-periods?company_id=${ctx.co.id}`)).filter((p) => p.status === 'open')
  for (const p of periods.slice(0, 3)) { await post('alice', `/fiscal-periods/${p.id}/close`); tick('fiscal periods closed'); log(`   closed ${p.name}`) }
}

// What the seeder owes: a test of its own result.
export async function selfCheck(ctx) {
  const problems = []
  const num = await get('alice', '/audit/numbering/status')
  if (!num.ok) problems.push(`numbering audit: ${JSON.stringify(num.series.filter((s) => !s.ok)).slice(0, 300)}`)
  const chains = await post('alice', '/audit/chain/verify')
  for (const c of chains) if (!c.last_verified?.ok) problems.push(`hash chain ${c.chain} did not verify: ${JSON.stringify(c.last_verified)}`)
  const tb = await get('alice', `/trial-balance?company_id=${ctx.co.id}&from=2025-01-01&to=2027-12-31`)
  const totals = tb.totals ?? []
  for (const t of totals) if (Number(t.debit) !== Number(t.credit)) problems.push(`trial balance ${t.currency}: debit ${t.debit} is not credit ${t.credit}`)
  if (problems.length) throw new Error(`self-check failed: ${problems.join('; ')}`)
  log('   self-check passed: no numbering gaps, chains verify, trial balance balances')
}
