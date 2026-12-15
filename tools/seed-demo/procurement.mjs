// Procurement and payables: requisitions in every status, purchase orders in every status (approvals, partial receipts and
// back-orders, a two-step workflow), supplier invoices matched to receipts, and payments (full and partial).
import { all, get, post, put, attempt, idem, ago, addDays, rnd, between, pick, money, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'

const cost = (sku) => C.PRODUCTS.find((p) => p[0] === sku)[4]
const category = (sku) => C.PRODUCTS.find((p) => p[0] === sku)[3]
const FX = { USD: 87.5, EUR: 95 } // only used to turn an INR cost into a plausible foreign price
const taxCodeFor = (sku) => (category(sku) === 'Packaging' ? 'GST12-IN' : 'GST18-IN')

/** A realistic order quantity for a product: a lot worth roughly lo..hi rupees, rounded to a size people actually order. */
function lot(sku, lo = 20000, hi = 180000) {
  const c = cost(sku)
  const step = c < 5 ? 500 : c < 30 ? 100 : c < 150 ? 25 : c < 1000 ? 5 : 1
  return Math.max(step, Math.round((lo + rnd() * (hi - lo)) / c / step) * step)
}
const priceOf = (sku, cur) => money(cost(sku) * (0.96 + rnd() * 0.1) / (FX[cur] ?? 1))

function procurementKit(ctx) {
  const wh = ctx.wh
  const supCode = (code) => ctx.sup[code]
  const taxId = (code) => ctx.tax[code].id
  const unitSuppliers = C.SUPPLIERS.filter((s) => s[5] === 'INR')

  async function newPO({ sup, whCode = 'MAIN', skus, cur = 'INR', note, expected, project, by = 'priya', qtys }) {
    const s = C.SUPPLIERS.find((x) => x[0] === sup)
    const chosen = skus ?? [...s[6]].sort(() => rnd() - 0.5).slice(0, between(2, Math.min(4, s[6].length)))
    const lines = chosen.map((sku) => ({ product_id: ctx.prod[sku].id, quantity: String(qtys?.[sku] ?? lot(sku)), unit_price: priceOf(sku, cur), tax_code_id: taxId(taxCodeFor(sku)) }))
    const po = await post(by, '/purchase-orders', { supplier_id: supCode(sup).id, warehouse_id: wh[whCode].id, currency: cur, expected_date: expected ?? ago(-between(5, 25)),
      notes: note ?? null, extensions: project ? { project_code: project } : {}, lines })
    tick('purchase orders')
    return po
  }
  const approve = async (po, by = 'rahul') => { const r = await post(by, `/purchase-orders/${po.id}/approve`); tick('purchase orders approved'); return r }
  async function receive(po, fraction, note) {
    const cur = await get('arjun', `/purchase-orders/${po.id}`)
    const lines = cur.lines.map((l) => {
      const open = Number(l.quantity) - Number(l.received_quantity)
      const q = fraction >= 1 ? open : Math.max(1, Math.floor(open * fraction))
      return { purchase_order_line_id: l.id, quantity: String(q) }
    }).filter((l) => Number(l.quantity) > 0)
    const rc = await post('arjun', `/purchase-orders/${po.id}/receipts`, { notes: note ?? null, lines }, idem())
    tick('goods receipts')
    return rc
  }

  // ---- requisitions in every status
  async function requisitions() {
  await put('alice', '/requisition-approval-policy', { currency: 'INR', min_amount: '250000' })
  const reqLines = (skus) => skus.map((sku) => ({ product_id: ctx.prod[sku].id, quantity: String(lot(sku, 8000, 60000)) }))
  const newReq = async (skus, reason, estimate, by = 'priya', whCode = 'MAIN') => {
    const r = await post(by, '/purchase-requisitions', { warehouse_id: wh[whCode].id, reason, estimated_amount: estimate, needed_by: ago(-between(7, 30)), lines: reqLines(skus) })
    tick('requisitions')
    return r
  }
  await newReq(['GLOVES-PR', 'HELMET'], 'Safety stock for the new shift', '24000')
  await newReq(['CUT-DISC-4', 'DRILL-10'], 'Workshop consumables for Q1', '31000')
  const rSub = await newReq(['BRG-6204', 'OIL-SEAL-35'], 'Bearings for the pump line', '82000')
  await post('priya', `/purchase-requisitions/${rSub.id}/submit`)
  const rSub2 = await newReq(['MOTOR-1HP'], 'Motors for the fan order from Metro Cement', '186000', 'priya', 'PUNE')
  await post('priya', `/purchase-requisitions/${rSub2.id}/submit`)
  const rBig = await newReq(['MOTOR-3HP', 'VFD-2.2KW'], 'Large panel order: motors and drives', '540000') // above the threshold: two approvers
  await post('priya', `/purchase-requisitions/${rBig.id}/submit`)
  await post('rahul', `/purchase-requisitions/${rBig.id}/approve`) // first of two approvals; the second is still waiting
  const approvedOnly = []
  for (const [skus, reason, est] of [[['CARTON-L', 'STRAP-ROLL'], 'Packaging for the December dispatches', '66000'], [['HEX-BOLT-M12', 'LOCK-NUT-M10'], 'Fasteners below reorder level', '45000']]) {
    const r = await newReq(skus, reason, est); await post('priya', `/purchase-requisitions/${r.id}/submit`); await post('rahul', `/purchase-requisitions/${r.id}/approve`); approvedOnly.push(r)
  }
  const converted = []
  for (const [sku, sup] of [['MS-SHEET-2MM', 'SUP-DECCAN'], ['PAINT-GREY', 'SUP-COASTAL'], ['CONTACTOR-25A', 'SUP-BHARATELEC']]) {
    const r = await newReq([sku], `Replenish ${sku}`, '90000'); await post('priya', `/purchase-requisitions/${r.id}/submit`); await post('rahul', `/purchase-requisitions/${r.id}/approve`)
    const full = await get('priya', `/purchase-requisitions/${r.id}`)
    const po = await post('priya', `/purchase-requisitions/${r.id}/convert`, { supplier_id: supCode(sup).id, expected_date: ago(-12), notes: `From ${full.number ?? r.number}`,
      prices: full.lines.map((l) => ({ requisition_line_id: l.id, unit_price: priceOf(sku, 'INR'), tax_rate: '18' })) })
    tick('requisitions converted'); tick('purchase orders'); converted.push(po)
  }
  for (const [skus, why] of [[['LED-PANEL-40W'], 'Showroom lighting upgrade, not budgeted'], [['BUBBLE-WRAP', 'CARTON-S'], 'Duplicate of an earlier request']]) {
    const r = await newReq(skus, 'Requested by stores', '38000'); await post('priya', `/purchase-requisitions/${r.id}/submit`)
    await post('rahul', `/purchase-requisitions/${r.id}/reject`, { reason: why }); tick('requisitions rejected')
  }
  const rc = await newReq(['SWITCH-IP65'], 'Spare isolators (no longer needed)', '9000'); await post('priya', `/purchase-requisitions/${rc.id}/cancel`)
  // two of the orders made from requisitions go on: one is approved and received, one approved, the third stays a draft
  for (const po of converted.slice(0, 2)) { await approve(po); if (po === converted[0]) await receive(po, 1) }
  }

  // ---- purchase orders, grouped by where they stand
  async function orders() {
  const A = [] // fully received
  const order = unitSuppliers.map((s) => s[0])
  for (let i = 0; i < 18; i++) {
    const sup = order[i % order.length]
    const po = await newPO({ sup, whCode: i % 6 === 5 ? 'PUNE' : 'MAIN', project: i % 4 === 0 ? 'PRJ-' + (2611 + i) : undefined,
      note: i % 3 === 0 ? 'Rate contract order, as per agreed price list' : null })
    await approve(po)
    if (i % 3 === 1) { await receive(po, 0.6, 'First lorry'); await receive(po, 1, 'Balance delivered') } else await receive(po, 1)
    A.push(po)
  }
  const B = [] // partly received: back-orders
  for (let i = 0; i < 6; i++) {
    const po = await newPO({ sup: order[(i * 2 + 1) % order.length], note: 'Supplier to ship the balance next week' })
    await approve(po); await receive(po, 0.3 + (i % 3) * 0.2, 'Part shipment'); B.push(po)
  }
  const poApproved = []
  for (let i = 0; i < 4; i++) { const po = await newPO({ sup: order[(i * 3) % order.length], project: i === 0 ? 'PRJ-2630' : undefined }); await approve(po); poApproved.push(po) }
  const usd = await newPO({ sup: 'SUP-TRANSASIA', cur: 'USD', skus: ['VFD-2.2KW', 'CONTACTOR-25A'], note: 'Import, FOB Shenzhen, advance invoice agreed' })
  await approve(usd)
  const eur = await newPO({ sup: 'SUP-RHEIN', cur: 'EUR', skus: ['BRG-NU208', 'BRG-6305'], note: 'Import, DAP Pune' })
  await approve(eur)
  const usd2 = await newPO({ sup: 'SUP-TRANSASIA', cur: 'USD', skus: ['MOTOR-1HP'], note: 'Sample lot for the export programme' }) // stays a draft
  for (let i = 0; i < 4; i++) await newPO({ sup: order[(i + 4) % order.length], note: i === 0 ? 'Awaiting price confirmation' : null }) // drafts
  const back = await newPO({ sup: 'SUP-KAVERI', note: 'Quantities to be reviewed' })
  await post('rahul', `/purchase-orders/${back.id}/send-back`, { reason: 'Quantity looks twice what we use in a quarter. Please check the stock first.' }); tick('purchase orders sent back')
  const cancelDraft = await newPO({ sup: 'SUP-GANGA', note: 'Supplier withdrew the offer' }); await post('priya', `/purchase-orders/${cancelDraft.id}/cancel`)
  const cancelApproved = await newPO({ sup: 'SUP-ORION', note: 'Requirement dropped' }); await approve(cancelApproved); await post('priya', `/purchase-orders/${cancelApproved.id}/cancel`)
  tick('purchase orders cancelled', 2)

  // ---- supplier invoices (entered by one accountant, posted by the other) and payments
  const invoices = []
  let seq = 400
  async function invoice(po, { daysAgo, terms, priceFactor = 1, postIt = true, by = 'meera', poster = 'nikhil', override }) {
    const cur = await get(by, `/purchase-orders/${po.id}`)
    const lines = cur.lines.filter((l) => Number(l.received_quantity) > 0 || override).map((l) => ({ po_line_no: l.line_no,
      quantity: Number(l.received_quantity) > 0 ? l.received_quantity : String(Math.max(1, Math.floor(Number(l.quantity) / 2))), unit_price: money(Number(l.unit_price) * priceFactor), tax_code_id: l.tax_code_id }))
    const inv = await post(by, '/supplier-invoices', { purchase_order_id: po.id,
      supplier_invoice_number: `${cur.supplier_name.split(' ')[0].slice(0, 3).toUpperCase()}/${daysAgo > 250 ? '25-26' : '26-27'}/${++seq}`,
      invoice_date: ago(daysAgo), due_date: ago(daysAgo - terms), lines })
    tick('supplier invoices')
    const out = { inv, posted: null, supplier_id: cur.supplier_id, daysAgo }
    if (!postIt) return out
    const r = override
      ? await attempt(poster, 'POST', `/supplier-invoices/${inv.header.id}/post`, { override_reason: override })
      : { status: 200, json: await post(poster, `/supplier-invoices/${inv.header.id}/post`, {}) }
    if (r.status !== 200) { log(`   invoice ${inv.header.id} stays a draft: ${r.status} ${JSON.stringify(r.json?.error)}`); return out }
    tick('supplier invoices posted')
    return { ...out, posted: r.json }
  }
  for (const [i, po] of A.entries()) {
    const daysAgo = Math.round(335 - i * 17.5 + between(-3, 3))
    invoices.push({ ...(await invoice(po, { daysAgo, terms: [30, 45, 30, 60][i % 4], postIt: i < 15, priceFactor: i === 16 ? 1.08 : 1 })), i })
  }
  for (const [i, po] of B.slice(0, 4).entries()) invoices.push({ ...(await invoice(po, { daysAgo: 70 - i * 15, terms: 30 })), i: 20 + i })
  // Foreign-currency invoices on goods still in transit: posted with the override that needs its own permission and a reason
  const fx = []
  for (const [po, d] of [[usd, 45], [eur, 30]])
    fx.push(await invoice(po, { daysAgo: d, terms: 30, override: 'Advance invoice agreed in the contract; goods are in transit', by: 'meera', poster: 'alice' }))

  // payments: the oldest invoices are settled, a few are part-paid, the newest (and two old ones) stay open for the aging reports
  const posted = invoices.filter((x) => x.posted).sort((a, b) => b.daysAgo - a.daysAgo)
  const leaveOpen = new Set([3, 6])
  let paid = 0
  for (const [k, x] of posted.entries()) {
    if (leaveOpen.has(x.i) || k >= 15) continue
    const total = Number(x.posted.header.total)
    const partial = k >= 11
    const amount = partial ? Math.round(total * (0.4 + rnd() * 0.2)) : total
    const pay = await post('meera', '/supplier-payments', { supplier_id: x.supplier_id, payment_date: ago(Math.max(2, x.daysAgo - between(18, 40))), reference: `NEFT-${between(100000, 999999)}`,
      allocations: [{ invoice_id: x.posted.header.id, amount: money(amount) }] })
    await post('nikhil', `/supplier-payments/${pay.header?.id ?? pay.id}/post`)
    tick(partial ? 'supplier payments (partial)' : 'supplier payments (full)'); paid++
  }
  // (paying a foreign-currency invoice is refused by the API today, ADR 0057, so the USD and EUR invoices stay open)
  void fx

  }

  // ---- a two-step approval workflow for purchase orders, then orders moving through it
  async function workflow() {
  const roles = ctx.role
  await put('alice', '/workflows/purchase_order', { steps: [
    // Step 1 is the admin role on purpose: administrators keep approving every ordinary order as before (an engine step is decided
    // by role, not by permission). Orders from 4,00,000 need a second, independent look from the approver role.
    { approver_kind: 'role', role_id: roles.admin, mode: 'any', name: 'Purchasing approval' },
    { approver_kind: 'role', role_id: roles.approver, mode: 'any', min_amount: '400000', currency: 'INR', name: 'Finance review (from 4,00,000)' }] })
  tick('workflows')
  const wf = async (po, who, comment) => post(who, `/workflows/purchase_order/${po.id}/decide`, { decision: 'approve', comment })
  const small = await newPO({ sup: 'SUP-NILGIRI', skus: ['CARTON-L', 'CARTON-S'], note: 'Routine packaging order' })
  await wf(small, 'carol', 'Within budget')
  const big1 = await newPO({ sup: 'SUP-VEGA', skus: ['MOTOR-3HP'], qtys: { 'MOTOR-3HP': 32 }, note: 'Motors for the Metro Cement pumps', project: 'PRJ-2641' })
  await wf(big1, 'carol', 'Specification checked'); await wf(big1, 'rahul', 'Approved, delivery needed before the 20th')
  const big2 = await newPO({ sup: 'SUP-BHARATELEC', skus: ['VFD-2.2KW', 'CONTACTOR-25A'], qtys: { 'VFD-2.2KW': 40, 'CONTACTOR-25A': 100 }, note: 'Drives for the panel backlog' })
  await wf(big2, 'carol', 'Price is in line with the last order') // waits for the finance review
  await newPO({ sup: 'SUP-HIMALAYA', skus: ['SS-SHEET-1.5'], note: 'Stainless sheet for panels' })
  }

  return { requisitions, orders, workflow }
}
export const procurement = (ctx) => procurementKit(ctx)
