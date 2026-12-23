// A year of trading as a discrete-event simulation. Purchase orders, goods receipts, supplier invoices and payments; sales
// orders, deliveries, customer invoices and receipts; the monthly journals. Every document is made through the real API with its
// own date (the API accepts a document date: ADR 0038), in date order, so the stock, the ledgers and the document numbers
// read as if the year had really happened. Seasonality: the fourth calendar quarter is the peak (H.SEASON).
import { ApiError, get, post, idem, TODAY, addDays, daysBetween, rnd, between, pick, money, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'
import * as H from './history-data.mjs'
import { START, monthStart, monthEnd, nextMonthStart, rateAt, costOf, unitOf, whOf, isFinished } from './history.mjs'

const SO_PER_MONTH = Number(process.env.SEED_SALES_PER_MONTH ?? 26) // average, before seasonality
const SALES_FX = { USD: 'C-HUDSONBAY C-LAKESHORE C-SUNDERLAND'.split(' '), EUR: ['C-NORDHAFEN', 'C-ALSTERTOR'] }
const idOf = (r) => r.id ?? r.header?.id ?? r.order?.id
const dow = (d) => new Date(`${d}T00:00:00Z`).getUTCDay()
const hash = (s) => [...s].reduce((h, ch) => (h * 31 + ch.charCodeAt(0)) >>> 0, 7)
const monthOf = (d) => +d.slice(5, 7) - 1

export async function simulate(ctx) {
  const stock = new Map(), commit = new Map(), onOrder = new Map(), sold = new Map()
  const key = (wh, sku) => `${wh}|${sku}`
  for (const r of ctx.openingStock) stock.set(key(r.warehouse_code, r.product_sku), Number(r.quantity))
  const skips = []
  const stat = { ap90: 0, ar90: 0 }
  const taxIn = (sku) => ctx.tax[C.PRODUCTS.find((p) => p[0] === sku)[3] === 'Packaging' ? 'GST12-IN' : 'GST18-IN'].id
  const taxOut = ctx.tax['GST18-OUT'].id

  // ------------------------------------------------------------ the event queue
  const q = []
  let seq = 0
  const at = (date, label, fn) => {
    if (date > TODAY) return
    let i = q.length
    while (i > 0 && q[i - 1].date > date) i--
    q.splice(i, 0, { date, seq: seq++, label, fn })
  }
  // A refusal the data can cause (stock used elsewhere, a price outside tolerance) skips THAT document and is listed at the end;
  // anything else, or too many of them, stops the run.
  const step = async (label, fn) => {
    try { return (await fn()) ?? true } catch (e) {
      if (!(e instanceof ApiError) || ![409, 422].includes(e.status) || skips.length >= 25) throw e
      skips.push(`${label}: ${e.message}`)
      log(`   skipped ${label}: ${e.message.slice(0, 160)}`)
      return false
    }
  }

  // ------------------------------------------------------------ paying: who pays when, which leaves the aging reports filled
  // Open invoices by how overdue they are today: mostly not yet due or a few days late, a tail of old ones (capped, they are the exception).
  function planPay(due, invoiceDate, side) {
    const over = daysBetween(due, TODAY)
    const pOpen = over < 0 ? 0.88 : over <= 30 ? 0.5 : over <= 60 ? 0.3 : over <= 90 ? 0.13 : 0.04
    if (rnd() < pOpen && !(over > 90 && stat[side] >= 6)) { if (over > 90) stat[side]++; return null }
    const date = addDays(due, between(-8, over > 60 ? 35 : 20))
    const when = date <= invoiceDate ? addDays(invoiceDate, between(2, 9)) : date
    return when > TODAY ? null : { date: when, part: rnd() < 0.1 ? 0.4 + rnd() * 0.3 : 1 }
  }

  // ------------------------------------------------------------ purchasing
  const supplierList = H.SUPPLIERS.map((s) => ({ code: s[0], name: s[1], tier: s[2], terms: s[3], cur: s[4], skus: s[5] }))
  const bySupplier = new Map(supplierList.map((s) => [s.code, s]))
  const choosers = new Map()
  const supplierFor = (sku) => {
    const list = supplierList.filter((s) => s.cur === 'INR' && s.skus.includes(sku)).flatMap((s) => (s.tier === 'Preferred' ? [s, s] : [s]))
    const n = (choosers.get(sku) ?? 0) + 1
    choosers.set(sku, n)
    return list[(n + hash(sku)) % list.length]
  }
  const lead = (s) => 5 + (hash(s.code) % 12) + (s.cur === 'INR' ? 0 : 14)
  const priceIn = (sku, cur, d) => money(costOf(sku) * (0.96 + rnd() * 0.08) / rateAt(cur, d))
  const lot = (sku, need) => {
    const c = costOf(sku)
    const step = c < 5 ? 500 : c < 50 ? 100 : c < 500 ? 10 : c < 5000 ? 5 : 1
    return Math.max(step, Math.ceil(need / step) * step)
  }
  let invoiceSeq = 300

  async function poFlow(d, sup, items, opts = {}) {
    const wh = whOf(items[0].sku)
    const cur = sup.cur
    const created = await step(`PO ${sup.code} ${d}`, () => post('priya', '/purchase-orders', {
      supplier_id: ctx.sup[sup.code].id, warehouse_id: ctx.wh[wh].id, currency: cur,
      ...(cur === 'INR' ? {} : { exchange_rate: String(rateAt(cur, d)) }),
      order_date: d, expected_date: addDays(d, lead(sup) + 2),
      notes: opts.note ?? (rnd() < 0.12 ? 'Rate contract order, as per agreed price list' : null),
      extensions: rnd() < 0.18 ? { project_code: `PRJ-${between(2601, 2698)}` } : {},
      lines: items.map(({ sku, qty }) => ({ product_id: ctx.prod[sku].id, quantity: String(qty), unit_price: priceIn(sku, cur, d), tax_code_id: taxIn(sku) })) }))
    if (!created) return
    tick('purchase orders')
    const po = (await step('PO read', () => get('priya', `/purchase-orders/${created.id ?? created.header?.id}`)))
    if (!po) return
    const id = po.header?.id ?? po.id
    const pn = po.number ?? po.header?.number
    const lines = (po.lines ?? []).map((l) => ({ ...l, left: Number(l.quantity) }))
    for (const it of items) onOrder.set(it.sku, (onOrder.get(it.sku) ?? 0) + it.qty)
    const approveOn = addDays(d, between(0, 2))
    if (opts.draftOnly) return po
    const cancelled = rnd() < 0.03
    at(approveOn, 'approve PO', async () => {
      if (!(await step(`approve ${pn}`, () => post(rnd() < 0.8 ? 'rahul' : 'carol', `/purchase-orders/${id}/approve`)))) return
      tick('purchase orders approved')
      if (cancelled) {
        at(addDays(approveOn, 3), 'cancel PO', async () => {
          if (await step(`cancel ${pn}`, () => post('priya', `/purchase-orders/${id}/cancel`))) {
            tick('purchase orders cancelled')
            for (const it of items) onOrder.set(it.sku, onOrder.get(it.sku) - it.qty)
          }
        })
        return
      }
      const kind = rnd()
      const first = addDays(approveOn, lead(sup) + between(-2, 4))
      const received = []
      const receive = (date, fraction, last) => at(date, 'receive PO', async () => {
        const body = lines.map((l) => ({ purchase_order_line_id: l.id, quantity: String(last && fraction === 1 ? l.left : Math.max(1, Math.floor(l.left * fraction))) }))
          .filter((l) => Number(l.quantity) > 0)
        const rc = await step(`receipt ${pn}`, () => post('arjun', `/purchase-orders/${id}/receipts`, { received_on: date, notes: kind > 0.72 && !last ? 'First lorry' : null, lines: body }, idem()))
        if (!rc) return
        tick('goods receipts')
        for (const b of body) {
          const l = lines.find((x) => x.id === b.purchase_order_line_id)
          const sku = C.PRODUCTS.find((p) => ctx.prod[p[0]].id === l.product_id)[0]
          l.left -= Number(b.quantity)
          stock.set(key(wh, sku), (stock.get(key(wh, sku)) ?? 0) + Number(b.quantity))
          onOrder.set(sku, Math.max(0, (onOrder.get(sku) ?? 0) - Number(b.quantity)))
          received.push({ line_no: l.line_no, quantity: Number(b.quantity), unit_price: l.unit_price, tax_code_id: l.tax_code_id, sku })
        }
        if (last) invoice(addDays(date, between(1, 7)), received)
      })
      if (kind < 0.72) receive(first, 1, true)
      else if (kind < 0.93) { const f = 0.5 + rnd() * 0.3; receive(first, f, false); receive(addDays(first, between(5, 12)), 1, true) }
      else { // short supply: the balance never arrives (a back-order stays open) and is taken off the expected stock
        receive(first, 0.5 + rnd() * 0.3, false)
        at(addDays(first, 1), 'drop balance', () => { for (const l of lines) { const sku = C.PRODUCTS.find((p) => ctx.prod[p[0]].id === l.product_id)[0]; onOrder.set(sku, Math.max(0, (onOrder.get(sku) ?? 0) - l.left * 0.5)) } })
        // (invoiced for what arrived, a week after)
        at(addDays(first, 8), 'invoice short PO', () => invoice(addDays(first, 8), received))
      }
    })

    function invoice(date, got) {
      at(date, 'supplier invoice', async () => {
        const agg = new Map()
        for (const r of got) { const a = agg.get(r.line_no); agg.set(r.line_no, a ? { ...a, quantity: a.quantity + r.quantity } : { ...r }) }
        const factor = rnd() < 0.05 ? 1.012 : 1
        const by = invoiceSeq % 2 ? 'meera' : 'nikhil', poster = invoiceSeq % 2 ? 'nikhil' : 'meera'
        const inv = await step(`invoice ${pn}`, () => post(by, '/supplier-invoices', { purchase_order_id: id,
          supplier_invoice_number: `${sup.code.slice(4, 7)}/${START.slice(2, 4) === date.slice(2, 4) ? date.slice(2, 4) : date.slice(2, 4)}/${++invoiceSeq}`,
          invoice_date: date, due_date: addDays(date, sup.terms),
          lines: [...agg.values()].map((r) => ({ po_line_no: r.line_no, quantity: String(r.quantity), unit_price: money(Number(r.unit_price) * factor), tax_code_id: r.tax_code_id })) }))
        if (!inv) return
        tick('supplier invoices')
        const draftForever = rnd() < 0.02 && daysBetween(date, TODAY) < 30 // a recent one nobody has posted yet
        if (draftForever) return
        const posted = await step(`post invoice ${pn}`, () => post(poster, `/supplier-invoices/${inv.header.id}/post`, {}))
        if (!posted) return
        tick('supplier invoices posted')
        const total = Number(posted.header.total)
        const plan = planPay(addDays(date, sup.terms), date, 'ap90')
        if (!plan) return
        at(plan.date, 'supplier payment', async () => {
          const pay = await step(`payment ${pn}`, () => post('meera', '/supplier-payments', { supplier_id: ctx.sup[sup.code].id, payment_date: plan.date,
            reference: `NEFT-${between(100000, 999999)}`, allocations: [{ invoice_id: posted.header.id, amount: money(plan.part === 1 ? total : total * plan.part) }] }))
          if (pay && await step(`post payment ${pn}`, () => post('nikhil', `/supplier-payments/${pay.header?.id ?? pay.id}/post`))) tick(plan.part === 1 ? 'supplier payments' : 'supplier payments (partial)')
        })
      })
    }
    return po
  }

  // Reorder run: the storekeeper's rule. Order up to about seven weeks of the recent demand when the position falls under four.
  function monthlyDemand(sku, d) {
    const nominal = H.nominalMonthly(costOf(sku), unitOf(sku))
    const recent = (sold.get(sku) ?? []).filter(([sd]) => daysBetween(sd, d) <= 60 && daysBetween(sd, d) >= 0).reduce((s, [, n]) => s + n, 0)
    return daysBetween(START, d) < 60 ? nominal * H.SEASON[monthOf(d)] : Math.max(recent / 2, nominal * 0.15)
  }
  async function reorder(d) {
    const needs = []
    for (const [sku, , unit, , cost] of C.PRODUCTS) {
      const wh = whOf(sku)
      const monthly = monthlyDemand(sku, d)
      const pos = (stock.get(key(wh, sku)) ?? 0) - (commit.get(key(wh, sku)) ?? 0) + (onOrder.get(sku) ?? 0)
      const point = Math.max(1, monthly * 0.9)
      if (pos < point) needs.push({ sku, wh, urgency: pos / point, qty: lot(sku, monthly * 1.8 - pos) })
    }
    needs.sort((a, b) => a.urgency - b.urgency)
    const groups = new Map()
    for (const n of needs) { const s = supplierFor(n.sku); if (!groups.has(s.code)) groups.set(s.code, []); groups.get(s.code).push(n) }
    let made = 0
    for (const [code, items] of groups) {
      if (made++ >= 3) break
      await poFlow(d, bySupplier.get(code), items.slice(0, 5).map((n) => ({ sku: n.sku, qty: n.qty })))
    }
  }

  // ------------------------------------------------------------ sales
  const customerList = H.CUSTOMERS.map((c) => ({ code: c[0], name: c[1], terms: c[2], cur: c[4] }))
  const inrCustomers = customerList.filter((c) => c.cur === 'INR')
  const weights = inrCustomers.map((_, i) => 1 / (i + 3) ** 0.55)
  const pickCustomer = () => { let r = rnd() * weights.reduce((a, b) => a + b, 0); for (const [i, w] of weights.entries()) { r -= w; if (r <= 0) return inrCustomers[i] } return inrCustomers[0] }
  const priceOut = (sku, cur, d) => money((H.PRICES[sku] ?? costOf(sku) * 1.5) * (0.97 + rnd() * 0.06) / rateAt(cur, d))
  const allSkus = C.PRODUCTS.map((p) => p[0])
  const lineWeight = (sku) => (isFinished(sku) ? 3 : 1)
  const pickSku = (taken) => { const pool = allSkus.filter((s) => !taken.has(s)); let r = rnd() * pool.reduce((a, s) => a + lineWeight(s), 0); for (const s of pool) { r -= lineWeight(s); if (r <= 0) return s } return pool[0] }
  let customerInvoiceSeq = 0

  async function soFlow(d, cust, forced = {}) {
    const cur = cust.cur
    const fromWh = (sku) => whOf(sku)
    const want = forced.lines ?? between(1, 4)
    const taken = new Set(), lines = []
    const large = rnd() < 0.08 ? 3 : 1
    for (let i = 0; i < want * 3 && lines.length < want; i++) {
      const sku = pickSku(taken)
      taken.add(sku)
      const wh = fromWh(sku)
      const avail = (stock.get(key(wh, sku)) ?? 0) - (commit.get(key(wh, sku)) ?? 0)
      const nominal = H.nominalMonthly(costOf(sku), unitOf(sku))
      const lam = (SO_PER_MONTH * 2.4 * lineWeight(sku)) / allSkus.reduce((s, k) => s + lineWeight(k), 0)
      const desired = Math.max(1, Math.round((nominal / lam) * (0.4 + rnd() * 1.1) * large * (forced.scale ?? 1)))
      const qty = Math.min(desired, Math.floor(avail))
      if (qty < 1) continue
      // All lines of an order ship from one warehouse: finished goods from Pune, the rest from Main.
      if (lines.length && fromWh(lines[0].sku) !== wh) continue
      lines.push({ sku, qty, wh })
    }
    if (!lines.length) return
    const wh = lines[0].wh
    for (const l of lines) commit.set(key(wh, l.sku), (commit.get(key(wh, l.sku)) ?? 0) + l.qty)
    const so = await step(`SO ${cust.code} ${d}`, () => post('kavya', '/sales-orders', { customer_id: ctx.cust[cust.code].id, warehouse_id: ctx.wh[wh].id, currency: cur,
      ...(cur === 'INR' ? {} : { exchange_rate: String(rateAt(cur, d)) }), order_date: d, delivery_date: addDays(d, between(3, 12)),
      notes: rnd() < 0.3 ? 'Customer PO attached' : null, reserve_stock: false,
      lines: lines.map((l) => ({ product_id: ctx.prod[l.sku].id, quantity: String(l.qty), unit_price: priceOut(l.sku, cur, d), tax_code_id: taxOut })) }))
    const release = () => { for (const l of lines) commit.set(key(wh, l.sku), commit.get(key(wh, l.sku)) - l.qty) }
    if (!so) return release()
    tick('sales orders')
    for (const l of lines) { const a = sold.get(l.sku) ?? []; a.push([d, l.qty]); sold.set(l.sku, a) }
    const id = idOf(so)
    const recent = daysBetween(d, TODAY) < 10
    const fate = rnd()
    if (recent && fate < 0.18 && !forced.confirm) return // a few drafts the salesperson has not confirmed yet
    if (fate > 0.97 && !forced.confirm) { // customer withdrew
      at(d, 'confirm SO', async () => { if (await step('confirm SO', () => post('kavya', `/sales-orders/${id}/confirm`, {}))) at(addDays(d, 2), 'cancel SO', async () => { if (await step('cancel SO', () => post('kavya', `/sales-orders/${id}/cancel`))) { tick('sales orders cancelled'); release() } }) })
      return
    }
    at(d, 'confirm SO', async () => {
      let ok = await step(`confirm SO ${so.header?.number}`, async () => {
        const r = await attempt409(() => post('kavya', `/sales-orders/${id}/confirm`, {}))
        if (r === 'credit') await post('carol', `/sales-orders/${id}/confirm`, { override_reason: 'Customer is a long-standing account; finance agreed the extra limit' })
      })
      if (!ok) return release()
      tick('sales orders confirmed')
      const full = await step('read SO', () => get('kavya', `/sales-orders/${id}`))
      if (!full) return release()
      const ls = full.lines
      const split = rnd() < 0.15
      const first = addDays(d, between(1, 7))
      const deliver = (date, fraction, rest) => at(date, 'deliver', async () => {
        const body = ls.map((l) => ({ sales_order_line_id: l.id, quantity: String(rest ? l.left : Math.max(1, Math.floor(Number(l.quantity) * fraction))) })).filter((l) => Number(l.quantity) > 0)
        if (!body.length) return // the first delivery already took everything
        const dl = await step(`delivery ${(full.number ?? full.header?.number)}`, () => post(rnd() < 0.5 ? 'arjun' : 'kavya', `/sales-orders/${id}/deliveries`, { delivered_on: date, notes: `Delivered by truck MH12-${between(1000, 9999)}`, lines: body }))
        if (!dl) return
        tick('deliveries')
        for (const b of body) {
          const l = ls.find((x) => x.id === b.sales_order_line_id)
          const sku = C.PRODUCTS.find((p) => ctx.prod[p[0]].id === l.product_id)[0]
          const n = Number(b.quantity)
          l.left = (l.left ?? Number(l.quantity)) - n
          stock.set(key(wh, sku), stock.get(key(wh, sku)) - n); commit.set(key(wh, sku), commit.get(key(wh, sku)) - n)
        }
        invoice(addDays(date, between(0, 3)), dl)
      })
      for (const l of ls) l.left = Number(l.quantity)
      if (!split) deliver(first, 1, true)
      else { deliver(first, 0.6, false); deliver(addDays(first, between(3, 9)), 1, true) }
    })

    function invoice(date, dl) {
      at(date, 'customer invoice', async () => {
        const d0 = dl.header ?? dl
        const inv = await step(`customer invoice ${full0(so)}`, () => post('kavya', '/customer-invoices', { sales_order_id: id, invoice_date: date, due_date: addDays(date, cust.terms),
          lines: (dl.lines ?? d0.lines).map((l) => ({ delivery_id: d0.id, sales_order_line_id: l.sales_order_line_id, quantity: l.quantity, tax_code_id: taxOut })) }))
        if (!inv) return
        tick('customer invoices')
        const posted = await step('post customer invoice', () => post('meera', `/customer-invoices/${inv.header?.id ?? inv.id}/post`, {}))
        if (!posted) return
        tick('customer invoices posted')
        customerInvoiceSeq++
        if (cur === 'INR' && rnd() < 0.015 && daysBetween(date, TODAY) > 40) { // a credit note: the invoice is voided (a reversal, never a delete)
          at(addDays(date, 14), 'credit note', async () => { if (await step('void invoice', () => post('nikhil', `/customer-invoices/${posted.header.id}/void`, { entry_date: addDays(date, 14) }))) tick('credit notes') })
          return
        }
        const plan = planPay(addDays(date, cust.terms), date, 'ar90')
        if (!plan) return
        const total = Number(posted.header.total)
        at(plan.date, 'customer receipt', async () => {
          const r = await step('receipt', () => post('meera', '/customer-receipts', { customer_id: ctx.cust[cust.code].id, receipt_date: plan.date, reference: `RTGS-${between(100000, 999999)}`,
            allocations: [{ invoice_id: posted.header.id, amount: money(plan.part === 1 ? total : total * plan.part) }] }))
          if (r && await step('post receipt', () => post('nikhil', `/customer-receipts/${r.header?.id ?? r.id}/post`))) tick(plan.part === 1 ? 'customer receipts' : 'customer receipts (partial)')
        })
      })
    }
    const full0 = (s) => s.header?.number ?? ''
  }
  async function attempt409(fn) {
    try { await fn(); return 'ok' } catch (e) { if (e instanceof ApiError && e.status === 409 && /credit/i.test(e.message)) return 'credit'; throw e }
  }

  // ------------------------------------------------------------ the days
  const dayTick = (d) => async () => {
    const wd = dow(d)
    if (wd === 0) return
    if (wd === 1 || wd === 3 || wd === 5) await reorder(d)
    const lam = (SO_PER_MONTH * H.SEASON[monthOf(d)]) / 26 * (wd === 6 ? 0.5 : 1)
    const n = Math.floor(lam) + (rnd() < lam % 1 ? 1 : 0)
    for (let i = 0; i < n; i++) await soFlow(d, pickCustomer())
  }
  for (let d = START; d <= TODAY; d = addDays(d, 1)) at(d, 'day', dayTick(d))

  // Foreign-currency trade: a few import orders (USD and EUR) and export orders through the year, so some invoices are settled
  // (with an exchange difference against the rate of the invoice) and the newest stay open for the month-end revaluation.
  const fxDays = [0.1, 0.27, 0.42, 0.58, 0.72, 0.86]
  const fxSup = { USD: ['SUP-MERIDIAN', 'SUP-SABLE'], EUR: ['SUP-FALKENBERG', 'SUP-LINDQVIST'] }
  for (const [i, f] of fxDays.entries()) for (const cur of ['USD', 'EUR']) {
    if (cur === 'EUR' && i % 2) continue
    const d = addDays(START, Math.round(f * (H.SEASON ? 355 : 355)) + (cur === 'EUR' ? 6 : 0))
    at(d, 'FX purchase', async () => {
      const s = bySupplier.get(fxSup[cur][i % 2])
      const skus = s.skus.slice(0, 2 + (i % 2))
      await poFlow(d, s, skus.map((sku) => ({ sku, qty: lot(sku, H.nominalMonthly(costOf(sku), unitOf(sku)) * 0.9) })), { note: `Import, ${cur === 'USD' ? 'FOB' : 'DAP'} Pune` })
    })
    at(addDays(d, 9), 'FX sale', async () => { await soFlow(addDays(d, 9), customerList.find((c) => c.code === SALES_FX[cur][i % SALES_FX[cur].length]), { lines: 2, scale: 0.7, confirm: true }) })
  }

  // ------------------------------------------------------------ the journals
  const journalSeen = new Set()
  async function journal({ by, poster, date, memo, lines, currency = 'INR', post: doPost = true, reverse }) {
    const a = ctx.acc
    if (journalSeen.has(`${date}|${memo}`)) return
    journalSeen.add(`${date}|${memo}`)
    const e = await post(by, '/journal-entries', { company_id: ctx.co.id, entry_date: date, currency, memo,
      lines: lines.map(([code, debit, credit, cc, description]) => ({ account_id: a[code], debit: money(debit), credit: money(credit), cost_centre_id: cc ? ctx.cc[cc].id : null, description: description ?? null })) })
    tick('journal entries')
    if (doPost) { await post(poster, `/journal-entries/${e.header.id}/post`); tick('journal entries posted') }
    if (reverse) { const r = await post(reverse[0], `/journal-entries/${e.header.id}/reverse`, { reason: 'Booked in error, reversed' }); await post(reverse[1], `/journal-entries/${r.header.id}/post`); tick('journal reversals') }
  }
  let flip = 0
  const pair = () => (flip++ % 2 ? ['nikhil', 'meera'] : ['meera', 'nikhil'])
  const NAMES = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']
  const startValue = ctx.openingValue
  at(START, 'take-on', async () => {
    const bank = 26_000_000, plant = 22_500_000, deposits = 600_000, loan = 12_000_000
    await journal({ by: 'meera', poster: 'nikhil', date: START, memo: 'Opening balances (take-on)', lines: [
      ['1100', bank, 0], ['1300', startValue, 0, null, 'Stock at cost, as counted'], ['1500', plant, 0], ['1600', deposits, 0],
      ['2400', 0, loan], ['3100', 0, bank + startValue + plant + deposits - loan]] })
  })
  for (let m = monthStart(START), i = 0; m <= TODAY; m = nextMonthStart(m), i++) {
    const y = +m.slice(0, 4), mo = +m.slice(5, 7), label = `${NAMES[mo - 1]} ${y}`
    const day = (n) => { const x = addDays(m, n - 1); return x > monthEnd(m) ? monthEnd(m) : x }
    const payDate = day(28)
    const salary = Math.round((950_000 + i * 12_000) / 1000) * 1000
    const split = [['PROD', 0.55], ['ADMIN', 0.2], ['SALES', 0.17], ['LOG', 0.08]]
    const pl = split.map(([cc, f]) => ['5300', Math.round(salary * f), 0, cc, `Payroll ${label}`])
    const payTotal = pl.reduce((s, l) => s + l[1], 0)
    const accrued = payDate > TODAY
    const when = accrued ? TODAY : payDate
    at(when, 'payroll', async () => { const [by, poster] = pair(); await journal({ by, poster, date: when, memo: accrued ? `Salaries ${label}, accrued (payroll not yet paid)` : `Salaries ${label}`, lines: [...pl, accrued ? ['2300', 0, payTotal] : ['1100', 0, payTotal]] }) })
    if (mo % 3 === 0) {
      at(day(5), 'rent', async () => { const [by, poster] = pair(); await journal({ by, poster, date: day(5), memo: 'Factory and office rent, quarter', lines: [['5400', 540_000, 0, 'ADMIN'], ['5400', 360_000, 0, 'LOG'], ['1100', 0, 900_000]] }) })
      const dd = day(27) > TODAY ? TODAY : day(27)
      at(dd, 'depreciation', async () => { const [by, poster] = pair(); await journal({ by, poster, date: dd, memo: 'Depreciation, plant and machinery', lines: [['5700', 468_750, 0], ['1500', 0, 468_750]] }) })
      at(day(30), 'interest', async () => { const [by, poster] = pair(); await journal({ by, poster: poster === 'meera' ? 'carol' : poster, date: day(30), memo: 'Term loan interest, quarter', lines: [['5800', 301_500 - i * 1_100, 0], ['1100', 0, 301_500 - i * 1_100]] }) })
    }
    if (mo % 2 === 0) at(day(14), 'utilities', async () => { const [by, poster] = pair(); await journal({ by, poster, date: day(14), memo: 'Electricity and water, bi-monthly', lines: [['5600', 184_000 + i * 3_100, 0, 'PROD'], ['5600', 46_000, 0, 'ADMIN'], ['1100', 0, 230_000 + i * 3_100]] }) })
    at(day(21), 'freight', async () => { const [by, poster] = pair(); const f = 118_000 + Math.round(H.SEASON[mo - 1] * 90_000); await journal({ by, poster, date: day(21), memo: `Outward freight, ${label}`, lines: [['5500', f, 0, 'LOG'], ['1100', 0, f]] }) })
    at(day(10), 'bank charges', async () => { const [by, poster] = pair(); await journal({ by, poster, date: day(10), memo: `Bank charges, ${label}`, lines: [['5800', 7_400 + (i % 4) * 900, 0], ['1100', 0, 7_400 + (i % 4) * 900]] }) })
    if (mo % 3 === 1) at(day(18), 'marketing', async () => { const [by, poster] = pair(); const amt = 120_000 + (hash(label) % 300) * 1000; await journal({ by, poster, date: day(18), memo: `Marketing and travel, ${label}`, lines: [['5950', amt, 0, 'SALES'], ['1100', 0, amt]] }) })
  }
  // Entries posted and later reversed (the correction is a reversal, never a delete), and a foreign-currency entry
  const mid = (n) => addDays(START, n)
  at(mid(120), 'reversed 1', () => journal({ by: 'nikhil', poster: 'meera', date: mid(120), memo: 'Electricity (duplicate booking)', lines: [['5600', 198_000, 0, 'PROD'], ['1100', 0, 198_000]], reverse: ['meera', 'nikhil'] }))
  at(mid(205), 'reversed 2', () => journal({ by: 'meera', poster: 'nikhil', date: mid(205), memo: 'Marketing accrual (wrong cost centre)', lines: [['5950', 275_000, 0, 'ADMIN'], ['1100', 0, 275_000]], reverse: ['nikhil', 'meera'] }))
  at(mid(300), 'usd entry', () => journal({ by: 'meera', poster: 'nikhil', date: mid(300), currency: 'USD', memo: 'Trade fair registration paid in USD', lines: [['5950', 2_400, 0, 'SALES'], ['1100', 0, 2_400]] }))

  // ------------------------------------------------------------ run it, oldest day first
  let month = ''
  while (q.length) {
    const ev = q.shift()
    if (ev.date.slice(0, 7) !== month) { month = ev.date.slice(0, 7); log(`   ${month}`) }
    await ev.fn()
  }
  ctx.sim = { stock, commit, onOrder, sold, skips }
  if (skips.length) log(`\n   ${skips.length} document(s) were skipped on purpose-built refusals (see above)`)
}
