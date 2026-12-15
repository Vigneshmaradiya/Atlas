// Sales and receivables: quotations in every status, sales orders in every status, deliveries (partial and full), invoices made
// from deliveries (back-dated through the year), receipts (full and partial), a credit note, and USD / EUR documents.
import { all, get, post, attempt, ago, ahead, between, rnd, money, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'

const idOf = (r) => r.id ?? r.header?.id ?? r.order?.id
const FX = { USD: 87.5, EUR: 95 }

async function stockMap() {
  const rows = await all('alice', '/stock/balances')
  return new Map(rows.map((r) => [`${r.warehouse_code}|${r.sku}`, Number(r.quantity) - Number(r.reserved)]))
}

export function salesKit(ctx) {
  let avail
  const inr = C.CUSTOMERS.filter((c) => c[5] === 'INR' && c[0] !== 'C-GLOBEX').map((c) => c[0])
  const taxOut = () => ctx.tax['GST18-OUT'].id

  // 1-3 sellable lines the warehouse can actually cover; takes the quantity off the local stock map
  function pickLines(whCode, cur = 'INR', maxLines = 3, bigger = false) {
    const skus = [...C.SELLABLE].sort(() => rnd() - 0.5)
    const lines = []
    const want = between(1, maxLines)
    for (const sku of skus) {
      const have = avail.get(`${whCode}|${sku}`) ?? 0
      if (have < 1 || lines.length >= want) continue
      const q = sku === 'ROLLER-60' ? Math.min(Math.floor(have), between(10, 40)) : Math.min(Math.floor(have), between(1, bigger ? 4 : 2))
      avail.set(`${whCode}|${sku}`, have - q)
      lines.push({ product_id: ctx.prod[sku].id, quantity: String(q), unit_price: money(C.PRICES[sku] * (0.97 + rnd() * 0.06) / (FX[cur] ?? 1)), tax_code_id: taxOut() })
    }
    return lines
  }

  async function quotations() {
    avail = await stockMap()
    const plan = ['draft', 'draft', 'draft', 'sent', 'sent', 'sent', 'accepted', 'accepted', 'accepted', 'accepted', 'expired', 'expired', 'rejected', 'rejected']
    const accepted = []
    const custs = C.CUSTOMERS.filter((c) => c[0] !== 'C-GLOBEX')
    for (const [i, st] of plan.entries()) {
      const cust = custs[i % custs.length]
      const cur = cust[5]
      const whCode = i % 5 === 4 ? 'PUNE' : 'MAIN'
      const lines = pickLines(whCode, cur, 3)
      if (!lines.length) continue
      const q = await post('kavya', '/quotations', { customer_id: ctx.cust[cust[0]].id, warehouse_id: ctx.wh[whCode].id, currency: cur, valid_until: ahead(st === 'draft' ? 20 : 30),
        notes: st === 'expired' ? 'Price held for 30 days' : 'Delivery ex-works, 2 weeks', lines })
      tick('quotations')
      const id = idOf(q)
      if (st === 'draft') continue
      await post('kavya', `/quotations/${id}/send`)
      if (st === 'accepted') { await post('kavya', `/quotations/${id}/accept`); accepted.push(id) }
      if (st === 'expired') await post('kavya', `/quotations/${id}/expire`)
      if (st === 'rejected') await post('kavya', `/quotations/${id}/reject`)
    }
    // three accepted quotations become sales orders (one per quotation); two are confirmed
    for (const [k, id] of accepted.slice(0, 3).entries()) {
      const so = await post('kavya', `/quotations/${id}/sales-order`)
      tick('sales orders (from quotations)')
      if (k < 2) { await post('kavya', `/sales-orders/${idOf(so)}/confirm`, {}); tick('sales orders confirmed') }
    }
  }

  async function orders(planArg) {
    avail = await stockMap()
    const plan = planArg ?? [...Array(9).fill('delivered'), 'usd', 'usd', 'eur', 'partial', 'partial', 'partial', 'partial', 'confirmed', 'confirmed', 'confirmed',
      'draft', 'draft', 'draft', 'cancelled', 'cancelled']
    const invs = []
    let n = 0
    for (const [i, st] of plan.entries()) {
      const pool = st === 'usd' ? ['C-HUDSON'] : st === 'eur' ? ['C-NORDLICHT'] : inr.filter((c) => c !== 'C-ZENITH' || st !== 'delivered')
      const code = pool[i % pool.length]
      const cust = C.CUSTOMERS.find((c) => c[0] === code)
      const cur = cust[5]
      const whCode = i % 4 === 3 ? 'PUNE' : 'MAIN'
      const lines = pickLines(whCode, cur, 3, st === 'delivered')
      if (!lines.length) { log(`   no stock left for plan item ${i} (${st}); skipped`); continue }
      const so = await post('kavya', '/sales-orders', { customer_id: ctx.cust[code].id, warehouse_id: ctx.wh[whCode].id, currency: cur, delivery_date: ahead(between(3, 20)),
        notes: i % 3 === 0 ? 'Customer PO attached' : null, reserve_stock: st === 'confirmed' && i % 2 === 0, lines })
      tick('sales orders')
      const id = idOf(so)
      if (st === 'draft') continue
      if (st === 'cancelled') { await post('kavya', `/sales-orders/${id}/cancel`); tick('sales orders cancelled'); continue }
      await post('kavya', `/sales-orders/${id}/confirm`, {}); tick('sales orders confirmed')
      if (st === 'confirmed') continue
      const full = await get('kavya', `/sales-orders/${id}`)
      const ls = full.lines ?? so.lines
      const partial = st === 'partial'
      const half = (l) => Math.max(1, Math.floor(Number(l.quantity) / 2))
      const dl = await post(i % 2 ? 'arjun' : 'kavya', `/sales-orders/${id}/deliveries`, { notes: `Delivered by truck MH12-${between(1000, 9999)}, signed by stores in-charge`,
        lines: ls.map((l) => ({ sales_order_line_id: l.id, quantity: partial ? String(half(l)) : l.quantity })) })
      tick(partial ? 'deliveries (partial)' : 'deliveries (full)')
      if (partial && n % 2 === 0) { // the rest follows in a second delivery
        const rest = ls.map((l) => ({ sales_order_line_id: l.id, quantity: String(Number(l.quantity) - half(l)) })).filter((l) => Number(l.quantity) > 0)
        if (rest.length) { await post('arjun', `/sales-orders/${id}/deliveries`, { notes: 'Balance quantity', lines: rest }); tick('deliveries (full)') }
      }
      // invoice the first delivery, dated back through the year
      const k = n++
      const daysAgo = Math.max(3, Math.round(330 - k * 22 + between(-4, 4)))
      const d = dl.header ?? dl
      const inv = await post('kavya', '/customer-invoices', { sales_order_id: id, invoice_date: ago(daysAgo), due_date: ago(daysAgo - cust[3]),
        lines: (dl.lines ?? d.lines).map((l) => ({ delivery_id: d.id, sales_order_line_id: l.sales_order_line_id, quantity: l.quantity, tax_code_id: taxOut() })) })
      tick('customer invoices')
      if (st === 'eur' || (st === 'partial' && k % 3 === 2)) continue // left as drafts
      const posted = await post('meera', `/customer-invoices/${inv.header?.id ?? inv.id}/post`, {})
      tick('customer invoices posted')
      invs.push({ posted, cust: code, cur, daysAgo, k, st })
    }
    // receipts: older invoices are paid in full, a few in part, the newest stay open (aging); one foreign-currency receipt is tried
    const inrInv = invs.filter((x) => x.cur === 'INR').sort((a, b) => b.daysAgo - a.daysAgo)
    for (const [j, x] of inrInv.entries()) {
      if (j >= 9 || j === 3) continue
      const total = Number(x.posted.header.total)
      const partial = j >= 6
      const r = await post('meera', '/customer-receipts', { customer_id: ctx.cust[x.cust].id, receipt_date: ago(Math.max(1, x.daysAgo - between(15, 40))), reference: `RTGS-${between(100000, 999999)}`,
        allocations: [{ invoice_id: x.posted.header.id, amount: money(partial ? total * (0.4 + rnd() * 0.3) : total) }] })
      await post('nikhil', `/customer-receipts/${r.header?.id ?? r.id}/post`)
      tick(partial ? 'customer receipts (partial)' : 'customer receipts (full)')
    }
    // a credit note: an unpaid posted invoice is voided (the correction is a reversal, never a delete)
    const open = inrInv.find((x, j) => j >= 9)
    if (open) { await post('nikhil', `/customer-invoices/${open.posted.header.id}/void`, { entry_date: ago(2) }); tick('credit notes') }
    const fx = invs.find((x) => x.cur !== 'INR')
    if (fx) {
      const r = await attempt('meera', 'POST', '/customer-receipts', { customer_id: ctx.cust[fx.cust].id, receipt_date: ago(3), reference: 'SWIFT', allocations: [{ invoice_id: fx.posted.header.id, amount: money(Number(fx.posted.header.total) * 0.5) }] })
      log(`   foreign-currency receipt: ${r.status === 200 ? 'accepted' : `refused (${r.json?.error?.message})`}`)
      if (r.status === 200) { await post('nikhil', `/customer-receipts/${r.json.header?.id ?? r.json.id}/post`); tick('customer receipts (partial)') }
    }
  }
  return { quotations, orders }
}
