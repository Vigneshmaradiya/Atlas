// Content for the 12-month history seeder (`--history`, `--fresh-tenant`). Every name is invented; e-mail addresses use the reserved
// .example and .test domains. Products, units and custom fields come from catalog.mjs (shared with the original seeder).
import * as C from './catalog.mjs'

export const WAREHOUSES = [
  { code: 'PUNE', name: 'Pune distribution centre' },
  { code: 'BLR', name: 'Bengaluru spares store' },
]

// [code, name, tier, payment terms in days, currency, SKUs it supplies]. Terms drive the due dates of its invoices.
export const SUPPLIERS = [
  ['SUP-KESTREL', 'Kestrel Fasteners Pvt Ltd', 'Preferred', 30, 'INR', ['HEX-BOLT-M10', 'HEX-BOLT-M12', 'LOCK-NUT-M10', 'SPR-WASHER-10']],
  ['SUP-ANVIL', 'Anvil and Thread Industries', 'Approved', 45, 'INR', ['ANCHOR-BOLT-16', 'SS-SCREW-M4', 'RIVET-4MM-PKT', 'HEX-BOLT-M10']],
  ['SUP-BLUEGUM', 'Bluegum Bolts and Fixings', 'Trial', 30, 'INR', ['HEX-BOLT-M12', 'SS-SCREW-M4', 'SPR-WASHER-10']],
  ['SUP-ORBITAL', 'Orbital Bearings Co', 'Preferred', 45, 'INR', ['BRG-6204', 'BRG-6305']],
  ['SUP-RIDGELINE', 'Ridgeline Bearing House', 'Approved', 30, 'INR', ['BRG-6204', 'BRG-NU208', 'BRG-6305']],
  ['SUP-MARIGOLD', 'Marigold Seals and Gaskets', 'Approved', 30, 'INR', ['OIL-SEAL-35']],
  ['SUP-VELLORE', 'Vellore Motors Ltd', 'Preferred', 60, 'INR', ['MOTOR-1HP', 'MOTOR-3HP', 'CAP-25UF']],
  ['SUP-TESSERA', 'Tessera Electric Drives', 'Approved', 45, 'INR', ['MOTOR-1HP', 'VFD-2.2KW', 'CONTACTOR-25A']],
  ['SUP-SPARROWHAWK', 'Sparrowhawk Controls', 'Approved', 30, 'INR', ['CONTACTOR-25A', 'SWITCH-IP65', 'VFD-2.2KW']],
  ['SUP-AMBER', 'Amber Switchgear Co', 'Approved', 45, 'INR', ['SWITCH-IP65', 'CONTACTOR-25A', 'CAP-25UF']],
  ['SUP-COPPERLINE', 'Copperline Cable House', 'Preferred', 30, 'INR', ['CABLE-CU-2.5', 'CU-WIRE-ENAM']],
  ['SUP-LUMEN', 'Lumen Lighting Works', 'Approved', 45, 'INR', ['LED-PANEL-40W']],
  ['SUP-GRANITE', 'Granite Steel Traders', 'Preferred', 30, 'INR', ['MS-ROD-20', 'MS-SHEET-2MM']],
  ['SUP-IRONWOOD', 'Ironwood Metals', 'Approved', 45, 'INR', ['MS-SHEET-2MM', 'MS-ROD-20', 'ALU-BAR-25']],
  ['SUP-SAFFRON', 'Saffron Alloys Ltd', 'Approved', 60, 'INR', ['SS-SHEET-1.5', 'ALU-BAR-25']],
  ['SUP-PINECONE', 'Pinecone Polymers', 'Approved', 30, 'INR', ['HDPE-GRAN']],
  ['SUP-TIDEWATER', 'Tidewater Chemicals and Lubricants', 'Approved', 45, 'INR', ['PAINT-GREY', 'THINNER', 'GREASE-EP2']],
  ['SUP-CARDAMOM', 'Cardamom Packaging Pvt Ltd', 'Preferred', 30, 'INR', ['CARTON-L', 'CARTON-S', 'BUBBLE-WRAP']],
  ['SUP-HARBOURLIGHT', 'Harbourlight Pallets and Straps', 'Approved', 30, 'INR', ['PALLET-WOOD', 'STRAP-ROLL']],
  ['SUP-REDFERN', 'Redfern Safety Supplies', 'Approved', 30, 'INR', ['GLOVES-PR', 'HELMET']],
  ['SUP-QUARRY', 'Quarry Tools and Abrasives', 'Trial', 45, 'INR', ['CUT-DISC-4', 'DRILL-10', 'WELD-ROD-315']],
  ['SUP-WREN', 'Wren Industrial Consumables', 'Trial', 30, 'INR', ['GLOVES-PR', 'CUT-DISC-4', 'WELD-ROD-315']],
  ['SUP-PELICAN', 'Pelican Pump Works', 'Preferred', 45, 'INR', ['PUMP-1HP', 'PUMP-3HP']],
  ['SUP-LARCH', 'Larch Fan Systems', 'Approved', 45, 'INR', ['FAN-IND-24']],
  ['SUP-HALCYON', 'Halcyon Panel Fabricators', 'Approved', 60, 'INR', ['PANEL-CTRL-A']],
  ['SUP-DOVETAIL', 'Dovetail Gearworks', 'Approved', 45, 'INR', ['GEARBOX-RS40']],
  ['SUP-ROLLMASTER', 'Rollmaster Conveyor Components', 'Approved', 30, 'INR', ['ROLLER-60']],
  ['SUP-MERIDIAN', 'Meridian Drives Trading Co', 'Approved', 30, 'USD', ['VFD-2.2KW', 'CONTACTOR-25A', 'MOTOR-1HP']],
  ['SUP-SABLE', 'Sable Electronics Export Co', 'Trial', 45, 'USD', ['CAP-25UF', 'SWITCH-IP65', 'LED-PANEL-40W']],
  ['SUP-FALKENBERG', 'Falkenberg Antriebstechnik GmbH', 'Approved', 30, 'EUR', ['BRG-NU208', 'BRG-6305']],
  ['SUP-LINDQVIST', 'Lindqvist Lager AB', 'Approved', 45, 'EUR', ['BRG-6204', 'OIL-SEAL-35']],
]

// [code, name, payment terms in days, credit limit, currency, e-mail local part]
export const CUSTOMERS = [
  ['C-ASHWATTHA', 'Ashwattha Engineering Works', 30, '8000000', 'INR'],
  ['C-BRAMBLE', 'Bramble Textile Mills', 45, '9000000', 'INR'],
  ['C-CORIANDER', 'Coriander Agro Industries', 30, '6000000', 'INR'],
  ['C-DUNLIN', 'Dunlin Marine Services', 30, '6000000', 'INR'],
  ['C-EMBERLY', 'Emberly Cement Ltd', 60, '15000000', 'INR'],
  ['C-FENNEL', 'Fennel Foods Pvt Ltd', 30, '5000000', 'INR'],
  ['C-GULMOHAR', 'Gulmohar Infra Projects', 45, '9000000', 'INR'],
  ['C-HAZEL', 'Hazel Water Solutions', 15, '3000000', 'INR'],
  ['C-IRIS', 'Iris General Hospital Trust', 30, '4000000', 'INR'],
  ['C-JUNIPER', 'Juniper Auto Components', 30, '8000000', 'INR'],
  ['C-KINGFISHER', 'Kingfisher Logistics Pvt Ltd', 15, '3000000', 'INR'],
  ['C-LANTERN', 'Lantern Tea Estates', 45, '5000000', 'INR'],
  ['C-MANGROVE', 'Mangrove Paper and Board', 45, '7000000', 'INR'],
  ['C-NIMBUS', 'Nimbus Cold Chain', 30, '5000000', 'INR'],
  ['C-OLEANDER', 'Oleander Pharma Packaging', 30, '6000000', 'INR'],
  ['C-PEPPERCORN', 'Peppercorn Spices Exports', 30, '4000000', 'INR'],
  ['C-QUINCE', 'Quince Dairy Cooperative', 45, '5000000', 'INR'],
  ['C-RAINTREE', 'Raintree Hotels and Resorts', 30, '3000000', 'INR'],
  ['C-SANDALWOOD', 'Sandalwood Furniture Co', 30, '3500000', 'INR'],
  ['C-TAMARIND', 'Tamarind Rice Mills', 45, '4500000', 'INR'],
  ['C-UMBER', 'Umber Mining Equipment', 60, '12000000', 'INR'],
  ['C-VETIVER', 'Vetiver Distillers', 30, '4000000', 'INR'],
  ['C-WILLOW', 'Willow Brook Plastics', 30, '5000000', 'INR'],
  ['C-XANTHUS', 'Xanthus Steel Fabricators', 45, '8000000', 'INR'],
  ['C-YARROW', 'Yarrow Irrigation Systems', 30, '4000000', 'INR'],
  ['C-ZINNIA', 'Zinnia Garments Pvt Ltd', 30, '3500000', 'INR'],
  ['C-ARBOR', 'Arbor Municipal Utilities', 60, '10000000', 'INR'],
  ['C-BASALT', 'Basalt Quarry and Aggregates', 45, '7000000', 'INR'],
  ['C-CEDARVIEW', 'Cedarview Warehousing', 30, '3000000', 'INR'],
  ['C-DAHLIA', 'Dahlia Bottlers Pvt Ltd', 30, '5000000', 'INR'],
  ['C-ELMHURST', 'Elmhurst Industrial Park Association', 45, '4000000', 'INR'],
  ['C-FALCONRY', 'Falconry Aerospace Fixtures', 30, '6000000', 'INR'],
  ['C-GINGER', 'Ginger Root Organics', 15, '1500000', 'INR'],
  ['C-HEATHER', 'Heather Valley Dairies', 30, '3000000', 'INR'],
  ['C-IVORY', 'Ivory Coast Engineering (India)', 45, '5000000', 'INR'],
  ['C-JASMINE', 'Jasmine Bakeries', 15, '1500000', 'INR'],
  ['C-HUDSONBAY', 'Hudson Bay Fluid Systems Inc', 30, '9000000', 'USD'],
  ['C-LAKESHORE', 'Lakeshore Process Equipment LLC', 45, '7000000', 'USD'],
  ['C-SUNDERLAND', 'Sunderland Pumps Ltd', 30, '6000000', 'USD'],
  ['C-NORDHAFEN', 'Nordhafen Maschinenbau GmbH', 45, '9000000', 'EUR'],
  ['C-ALSTERTOR', 'Alstertor Anlagenbau GmbH', 30, '6000000', 'EUR'],
]

export const slug = (name) => name.toLowerCase().replace(/[^a-z0-9]+/g, '').slice(0, 24)

// Nominal units sold per month for a product at the average of the year, by what it costs (a bolt moves in thousands, a motor in tens).
export const VOLUME = Number(process.env.SEED_VOLUME ?? 3.5) // multiplies every quantity: sized so the year earns a modest profit
export function nominalMonthly(cost, unit) {
  const scale = (unit === 'KG' ? 0.5 : 1) * VOLUME
  if (cost > 10000) return 9 * VOLUME
  if (cost > 2000) return 14 * VOLUME
  if (cost > 500) return 28 * VOLUME
  if (cost > 100) return 70 * scale
  if (cost > 20) return 220 * scale
  return 1400 * scale
}

// Calendar-month weights: the peak is the fourth calendar quarter (October to December, festive season and year-end budgets),
// March is a smaller push (the Indian fiscal year ends), April to June are quiet.
export const SEASON = [0.95, 0.9, 1.15, 0.8, 0.78, 0.85, 0.92, 0.97, 1.08, 1.3, 1.45, 1.35]

export const FINISHED = C.PRODUCTS.filter((p) => p[3] === 'Finished goods').map((p) => p[0])
export const PRICES = C.PRICES

// People of the organisation (the key is the handle the seeder signs in as). In a fresh tenant the two administrators stand in for alice and carol.
export const GLOBEX = { name: 'Globex Distribution Pvt Ltd', email: 'purchasing' }
export const GLOBEX_SKUS = ['PUMP-1HP', 'PUMP-3HP', 'FAN-IND-24', 'PANEL-CTRL-A', 'GEARBOX-RS40', 'ROLLER-60', 'CONTACTOR-25A', 'BRG-6305']
