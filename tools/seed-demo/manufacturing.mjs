// Manufacturing: bills of materials (one with a second version) and production orders in every status, including a shortage.
import { get, post, attempt, ago, log, tick } from './lib.mjs'
import * as C from './catalog.mjs'

// A second wave of finished goods so the sales phase has stock to deliver, then transfers between the three warehouses.
export async function stockMoves(ctx) {
  const main = ctx.wh.MAIN.id
  for (const [sku, q] of [['PUMP-1HP', 24], ['PUMP-3HP', 10], ['FAN-IND-24', 14], ['GEARBOX-RS40', 8], ['ROLLER-60', 100], ['PANEL-CTRL-A', 6]]) {
    const o = await post('divya', '/production-orders', { product_id: ctx.prod[sku].id, warehouse_id: main, quantity: String(q), due_date: ago(-5) })
    tick('production orders')
    await post('divya', `/production-orders/${o.order.id}/release`); tick('production orders released')
    await post('divya', `/production-orders/${o.order.id}/complete`, { quantity: String(q), receipt_warehouse_id: main }); tick('production completions')
  }
  const move = (from, to, items, notes) => post('arjun', '/stock-transfers', { from_warehouse_id: ctx.wh[from].id, to_warehouse_id: ctx.wh[to].id, notes,
    lines: Object.entries(items).map(([sku, q]) => ({ product_id: ctx.prod[sku].id, quantity: String(q) })) }).then(() => tick('stock transfers'))
  await move('MAIN', 'PUNE', { 'PUMP-1HP': 8, 'PUMP-3HP': 4, 'FAN-IND-24': 6, 'GEARBOX-RS40': 4, 'ROLLER-60': 40, 'PANEL-CTRL-A': 3 }, 'Restock the Pune dispatch centre')
  await move('MAIN', 'BLR', { 'BRG-6204': 40, 'OIL-SEAL-35': 60, 'CONTACTOR-25A': 10, 'SWITCH-IP65': 8 }, 'Spares for the Bengaluru service desk')
  await move('MAIN', 'PUNE', { 'CARTON-L': 80, 'STRAP-ROLL': 3, 'PALLET-WOOD': 10 }, 'Packing material')
  await move('PUNE', 'MAIN', { 'FAN-IND-24': 2 }, 'Returned from a cancelled dealer order')
  await move('BLR', 'MAIN', { 'HELMET': 4, 'GLOVES-PR': 10 }, 'Surplus safety kit')
  await move('MAIN', 'BLR', { 'BRG-6305': 20, 'HEX-BOLT-M10': 500 }, 'Monthly spares top-up')
}

export async function manufacturing(ctx) {
  const existing = await get('divya', '/boms')
  const have = new Set((existing.items ?? existing).map((b) => b.product_sku ?? b.sku))
  for (const [fg, comps] of Object.entries(C.BOMS)) {
    if (have.has(fg)) continue
    await post('divya', '/boms', { product_id: ctx.prod[fg].id, note: 'Standard build',
      lines: comps.map(([sku, q, scrap]) => ({ component_product_id: ctx.prod[sku].id, quantity_per: String(q), scrap_percent: String(scrap) })) })
    tick('bills of materials')
  }
  // a revision: the pump gets a stronger casing sheet (earlier versions stay)
  const p1 = C.BOMS['PUMP-1HP'].map(([sku, q, s]) => [sku, sku === 'MS-SHEET-2MM' ? 5 : q, s])
  if (!have.has('PUMP-1HP')) await post('divya', '/boms', { product_id: ctx.prod['PUMP-1HP'].id, note: 'Revision 2: heavier casing sheet after field failures',
    lines: p1.map(([sku, q, scrap]) => ({ component_product_id: ctx.prod[sku].id, quantity_per: String(q), scrap_percent: String(scrap) })) })

  const main = ctx.wh.MAIN.id
  const order = async (sku, quantity, due = 10) => { tick('production orders')
    const r = await post('divya', '/production-orders', { product_id: ctx.prod[sku].id, warehouse_id: main, quantity: String(quantity), due_date: ago(-due) })
    return { id: r.order.id } }
  const release = async (o) => { await post('divya', `/production-orders/${o.id}/release`); tick('production orders released') }
  const complete = async (o, q) => { await post('divya', `/production-orders/${o.id}/complete`, { quantity: String(q), receipt_warehouse_id: main }); tick('production completions') }

  const done = await order('PUMP-1HP', 8, 2); await release(done); await complete(done, 8)
  const partial = await order('PUMP-3HP', 4, 6); await release(partial); await complete(partial, 2)
  const roller = await order('ROLLER-60', 50, 3); await release(roller); await complete(roller, 50)
  const panel1 = await order('PANEL-CTRL-A', 1, 4); await release(panel1); await complete(panel1, 1)
  const reversed = await order('ROLLER-60', 20, 5); await release(reversed); await complete(reversed, 20)
  const full = await get('divya', `/production-orders/${reversed.id}`)
  await post('divya', `/production-orders/${reversed.id}/completions/${full.completions[0].id}/reverse`, { reason: 'Wrong heat-treatment batch, rolls scrapped' }); tick('production completions reversed')
  const rel = await order('FAN-IND-24', 6, 12); await release(rel)
  await order('GEARBOX-RS40', 3, 20) // draft
  await order('PANEL-CTRL-A', 60, 8) // draft: far more drives and contactors than the stores hold, so components run short (see Component shortages)
  const c1 = await order('FAN-IND-24', 2, 30); await post('divya', `/production-orders/${c1.id}/cancel`); tick('production orders cancelled')
  const c2 = await order('GEARBOX-RS40', 1, 15); await release(c2); await post('divya', `/production-orders/${c2.id}/cancel`); tick('production orders cancelled')
  const sh = await get('divya', '/production-shortages')
  log(`   shortage lines: ${(sh.items ?? sh).length}`)
}
