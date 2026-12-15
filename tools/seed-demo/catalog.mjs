// Master-data content for the demo: units, warehouses, custom fields, products, customers, suppliers, BOMs, opening stock.
// All names are fictional.

export const UNITS = [{ code: 'PKT', name: 'Packet' }, { code: 'ROLL', name: 'Roll' }, { code: 'L', name: 'Litre' }]

export const WAREHOUSES = [
  { code: 'PUNE', name: 'Pune distribution centre' },
  { code: 'BLR', name: 'Bengaluru spares store' },
]

export const CATEGORIES = ['Fasteners', 'Bearings', 'Electrical', 'Raw material', 'Packaging', 'Consumables', 'Finished goods']

export const CUSTOM_FIELDS = [
  { entity: 'product', key: 'category', label: 'Category', kind: 'select', options: CATEGORIES, position: 1 },
  { entity: 'product', key: 'hsn_code', label: 'HSN code', kind: 'text', max_length: 12, position: 2 },
  { entity: 'supplier', key: 'gstin', label: 'GSTIN', kind: 'text', max_length: 15, position: 1 },
  { entity: 'supplier', key: 'tier', label: 'Supplier tier', kind: 'select', options: ['Preferred', 'Approved', 'Trial'], position: 2 },
  { entity: 'purchase_order', key: 'project_code', label: 'Project code', kind: 'text', max_length: 20, position: 1 },
]

// [sku, name, unit, category, unit cost in INR (what we pay, or what it costs to make), HSN code]
export const PRODUCTS = [
  ['HEX-BOLT-M10', 'Hex bolt M10 x 40, zinc plated', 'PCS', 'Fasteners', 6.5, '73181500'],
  ['HEX-BOLT-M12', 'Hex bolt M12 x 60, zinc plated', 'PCS', 'Fasteners', 11, '73181500'],
  ['ANCHOR-BOLT-16', 'Anchor bolt 16 mm', 'PCS', 'Fasteners', 14, '73181500'],
  ['SS-SCREW-M4', 'Stainless steel screw M4', 'PCS', 'Fasteners', 1.2, '73181600'],
  ['SPR-WASHER-10', 'Spring washer 10 mm', 'PCS', 'Fasteners', 0.8, '73182200'],
  ['LOCK-NUT-M10', 'Lock nut M10', 'PCS', 'Fasteners', 2.2, '73181600'],
  ['RIVET-4MM-PKT', 'Pop rivet 4 mm, pack of 100', 'PKT', 'Fasteners', 120, '73182400'],
  ['BRG-6204', 'Ball bearing 6204 2RS', 'PCS', 'Bearings', 145, '84821010'],
  ['BRG-6305', 'Ball bearing 6305 2RS', 'PCS', 'Bearings', 210, '84821010'],
  ['BRG-NU208', 'Cylindrical roller bearing NU208', 'PCS', 'Bearings', 480, '84822000'],
  ['OIL-SEAL-35', 'Oil seal 35 x 52 x 7', 'PCS', 'Bearings', 38, '40169390'],
  ['MOTOR-1HP', 'Induction motor 1 HP, 4 pole', 'PCS', 'Electrical', 6200, '85015200'],
  ['MOTOR-3HP', 'Induction motor 3 HP, 4 pole', 'PCS', 'Electrical', 14800, '85015200'],
  ['CABLE-CU-2.5', 'Copper cable 2.5 sq mm, 90 m roll', 'ROLL', 'Electrical', 3400, '85444999'],
  ['CONTACTOR-25A', 'Power contactor 25 A', 'PCS', 'Electrical', 890, '85364900'],
  ['SWITCH-IP65', 'Isolator switch IP65', 'PCS', 'Electrical', 310, '85365000'],
  ['LED-PANEL-40W', 'LED panel light 40 W', 'PCS', 'Electrical', 640, '94054090'],
  ['CAP-25UF', 'Motor run capacitor 25 uF', 'PCS', 'Electrical', 95, '85322500'],
  ['VFD-2.2KW', 'Variable frequency drive 2.2 kW', 'PCS', 'Electrical', 9800, '85044090'],
  ['MS-ROD-20', 'Mild steel round rod 20 mm', 'KG', 'Raw material', 62, '72142000'],
  ['MS-SHEET-2MM', 'Mild steel sheet 2 mm', 'KG', 'Raw material', 58, '72085100'],
  ['SS-SHEET-1.5', 'Stainless steel 304 sheet 1.5 mm', 'KG', 'Raw material', 215, '72193300'],
  ['ALU-BAR-25', 'Aluminium flat bar 25 mm', 'KG', 'Raw material', 245, '76042100'],
  ['CU-WIRE-ENAM', 'Enamelled copper winding wire', 'KG', 'Raw material', 760, '85441100'],
  ['HDPE-GRAN', 'HDPE granules, natural', 'KG', 'Raw material', 118, '39012000'],
  ['PAINT-GREY', 'Industrial enamel paint, grey', 'L', 'Raw material', 380, '32091010'],
  ['THINNER', 'Paint thinner', 'L', 'Raw material', 140, '38140010'],
  ['GREASE-EP2', 'EP2 bearing grease', 'KG', 'Raw material', 330, '27101981'],
  ['CARTON-L', 'Corrugated carton, large', 'PCS', 'Packaging', 28, '48191010'],
  ['CARTON-S', 'Corrugated carton, small', 'PCS', 'Packaging', 14, '48191010'],
  ['PALLET-WOOD', 'Wooden pallet 1200 x 1000', 'PCS', 'Packaging', 420, '44152000'],
  ['STRAP-ROLL', 'PP strapping roll', 'ROLL', 'Packaging', 520, '39219099'],
  ['BUBBLE-WRAP', 'Bubble wrap, per metre', 'M', 'Packaging', 18, '39219099'],
  ['GLOVES-PR', 'Cut-resistant gloves, pair', 'PCS', 'Consumables', 65, '61169200'],
  ['CUT-DISC-4', 'Cutting disc 4 inch', 'PCS', 'Consumables', 45, '68042200'],
  ['WELD-ROD-315', 'Welding electrode 3.15 mm, packet', 'PKT', 'Consumables', 240, '83111000'],
  ['DRILL-10', 'HSS drill bit 10 mm', 'PCS', 'Consumables', 120, '82075000'],
  ['HELMET', 'Safety helmet', 'PCS', 'Consumables', 210, '65061010'],
  ['PUMP-1HP', 'Centrifugal pump 1 HP', 'PCS', 'Finished goods', 9100, '84137010'],
  ['PUMP-3HP', 'Centrifugal pump 3 HP', 'PCS', 'Finished goods', 21200, '84137010'],
  ['FAN-IND-24', 'Industrial exhaust fan 24 in', 'PCS', 'Finished goods', 11800, '84145930'],
  ['PANEL-CTRL-A', 'Motor control panel, type A', 'PCS', 'Finished goods', 17400, '85371000'],
  ['GEARBOX-RS40', 'Gearbox assembly RS-40', 'PCS', 'Finished goods', 13600, '84834000'],
  ['ROLLER-60', 'Conveyor roller 60 mm', 'PCS', 'Finished goods', 1180, '84313100'],
]

// List price per unit for finished goods; everything else sells at cost x 1.4.
export const PRICES = { 'PUMP-1HP': 14500, 'PUMP-3HP': 31500, 'FAN-IND-24': 18200, 'PANEL-CTRL-A': 29800, 'GEARBOX-RS40': 22500, 'ROLLER-60': 2150 }
export const SELLABLE = ['PUMP-1HP', 'PUMP-3HP', 'FAN-IND-24', 'PANEL-CTRL-A', 'GEARBOX-RS40', 'ROLLER-60']

// [code, name, email, payment terms (days), credit limit, currency]
export const CUSTOMERS = [
  ['C-SAHYADRI', 'Sahyadri Engineering Works', 'accounts@sahyadri-eng.example', 30, '5000000', 'INR'],
  ['C-LOTUS', 'Lotus Textile Mills', 'purchase@lotustextile.example', 45, '8000000', 'INR'],
  ['C-GREENFIELD', 'Greenfield Agro Industries', 'stores@greenfieldagro.example', 30, '3000000', 'INR'],
  ['C-BLUEOCEAN', 'Blue Ocean Marine Pvt Ltd', 'buying@blueocean-marine.example', 30, '4000000', 'INR'],
  ['C-METRO', 'Metro Cement Ltd', 'procurement@metrocement.example', 60, '12000000', 'INR'],
  ['C-KALINGA', 'Kalinga Foods Pvt Ltd', 'plant@kalingafoods.example', 30, '2500000', 'INR'],
  ['C-ARAVALI', 'Aravali Infra Projects', 'projects@aravali-infra.example', 45, '6000000', 'INR'],
  ['C-ZENITH', 'Zenith Water Solutions', 'orders@zenithwater.example', 15, '400000', 'INR'],
  ['C-UNITY', 'Unity Hospitals Trust', 'estates@unityhospitals.example', 30, '2000000', 'INR'],
  ['C-RUBY', 'Ruby Auto Components', 'sourcing@rubyauto.example', 30, '5000000', 'INR'],
  ['C-NORTHSTAR', 'Northstar Logistics', 'fleet@northstar-log.example', 15, '1500000', 'INR'],
  ['C-BRAHMA', 'Brahmaputra Tea Estates', 'factory@brahmaputratea.example', 45, '3500000', 'INR'],
  ['C-HUDSON', 'Hudson Valley Fluid Systems Inc', 'ap@hudsonfluid.example', 30, '9000000', 'USD'],
  ['C-NORDLICHT', 'Nordlicht Maschinenbau GmbH', 'einkauf@nordlicht-mb.example', 45, '9000000', 'EUR'],
  ['C-GLOBEX', 'Globex Distribution Pvt Ltd', 'bob@globex.test', 30, '10000000', 'INR'],
]

// [code, name, email, tier, GSTIN, currency, the SKUs it supplies]
export const SUPPLIERS = [
  ['SUP-KAVERI', 'Kaveri Fasteners Pvt Ltd', 'sales@kaverifasteners.example', 'Preferred', '29AABCK1234F1Z5', 'INR',
    ['HEX-BOLT-M10', 'HEX-BOLT-M12', 'ANCHOR-BOLT-16', 'SS-SCREW-M4', 'SPR-WASHER-10', 'LOCK-NUT-M10', 'RIVET-4MM-PKT']],
  ['SUP-SUNDARAM', 'Sundaram Bearings Co', 'orders@sundarambearings.example', 'Preferred', '33AAACS5678G1ZP', 'INR', ['BRG-6204', 'BRG-6305', 'OIL-SEAL-35']],
  ['SUP-VEGA', 'Vega Motors (India) Ltd', 'sales@vegamotors.example', 'Preferred', '27AABCV9012H1Z2', 'INR', ['MOTOR-1HP', 'MOTOR-3HP', 'CAP-25UF']],
  ['SUP-BHARATELEC', 'Bharat Electricals and Controls', 'quotes@bharatelec.example', 'Approved', '24AAACB3456J1Z8', 'INR',
    ['CONTACTOR-25A', 'SWITCH-IP65', 'LED-PANEL-40W', 'VFD-2.2KW']],
  ['SUP-PIONEER', 'Pioneer Cable House', 'sales@pioneercable.example', 'Approved', '07AABCP7890K1Z1', 'INR', ['CABLE-CU-2.5', 'CU-WIRE-ENAM']],
  ['SUP-DECCAN', 'Deccan Steel Traders', 'dispatch@deccansteel.example', 'Preferred', '36AAACD2345L1Z7', 'INR', ['MS-ROD-20', 'MS-SHEET-2MM']],
  ['SUP-HIMALAYA', 'Himalaya Alloys Ltd', 'sales@himalayaalloys.example', 'Approved', '03AABCH6789M1Z4', 'INR', ['SS-SHEET-1.5', 'ALU-BAR-25']],
  ['SUP-COASTAL', 'Coastal Chemicals and Lubricants', 'orders@coastalchem.example', 'Approved', '32AAACC1357N1Z9', 'INR', ['PAINT-GREY', 'THINNER', 'GREASE-EP2', 'HDPE-GRAN']],
  ['SUP-NILGIRI', 'Nilgiri Packaging Works', 'sales@nilgiripack.example', 'Approved', '33AABCN2468P1Z3', 'INR', ['CARTON-L', 'CARTON-S', 'PALLET-WOOD', 'STRAP-ROLL', 'BUBBLE-WRAP']],
  ['SUP-ORION', 'Orion Tools and Abrasives', 'enquiry@oriontools.example', 'Trial', '27AAACO3579Q1Z6', 'INR', ['GLOVES-PR', 'CUT-DISC-4', 'WELD-ROD-315', 'DRILL-10', 'HELMET']],
  ['SUP-GANGA', 'Ganga Industrial Supplies', 'sales@gangaindustrial.example', 'Trial', '09AABCG4680R1Z0', 'INR', ['GLOVES-PR', 'CUT-DISC-4', 'THINNER', 'HEX-BOLT-M10']],
  ['SUP-TRANSASIA', 'TransAsia Components Ltd', 'export@transasia-comp.example', 'Approved', '', 'USD', ['VFD-2.2KW', 'CONTACTOR-25A', 'MOTOR-1HP']],
  ['SUP-RHEIN', 'Rheinblick Antriebstechnik GmbH', 'vertrieb@rheinblick-at.example', 'Approved', '', 'EUR', ['BRG-NU208', 'BRG-6305']],
]

// Bills of materials: finished good -> [component SKU, quantity per unit, scrap %]
export const BOMS = {
  'PUMP-1HP': [['MOTOR-1HP', 1, 0], ['BRG-6204', 2, 0], ['OIL-SEAL-35', 2, 0], ['MS-SHEET-2MM', 4.5, 3], ['HEX-BOLT-M10', 8, 2], ['PAINT-GREY', 0.4, 5], ['CARTON-L', 1, 0]],
  'PUMP-3HP': [['MOTOR-3HP', 1, 0], ['BRG-6305', 2, 0], ['OIL-SEAL-35', 2, 0], ['MS-SHEET-2MM', 9, 3], ['HEX-BOLT-M12', 8, 2], ['PAINT-GREY', 0.7, 5], ['CARTON-L', 1, 0], ['PALLET-WOOD', 0.25, 0]],
  'FAN-IND-24': [['MOTOR-1HP', 1, 0], ['ALU-BAR-25', 3.2, 4], ['MS-ROD-20', 1.5, 2], ['BRG-6204', 2, 0], ['HEX-BOLT-M10', 6, 2], ['SPR-WASHER-10', 6, 2], ['PAINT-GREY', 0.3, 5], ['CARTON-L', 1, 0]],
  'PANEL-CTRL-A': [['CONTACTOR-25A', 3, 0], ['SWITCH-IP65', 2, 0], ['VFD-2.2KW', 1, 0], ['CABLE-CU-2.5', 0.05, 5], ['CAP-25UF', 2, 0], ['SS-SHEET-1.5', 6, 4], ['SS-SCREW-M4', 24, 2], ['CARTON-L', 1, 0]],
  'GEARBOX-RS40': [['BRG-NU208', 2, 0], ['BRG-6305', 2, 0], ['MS-ROD-20', 4, 3], ['GREASE-EP2', 0.5, 0], ['OIL-SEAL-35', 2, 0], ['HEX-BOLT-M12', 6, 2], ['PAINT-GREY', 0.2, 5]],
  'ROLLER-60': [['MS-ROD-20', 5.2, 3], ['BRG-6204', 2, 0], ['MS-SHEET-2MM', 1.1, 3], ['GREASE-EP2', 0.05, 0], ['CARTON-S', 1, 0]],
}

// Opening stock per warehouse. Cost is the product's unit cost. The VFD stays at 1 on purpose: it makes a shortage later.
export const OPENING = {
  MAIN: { 'HEX-BOLT-M10': 4000, 'HEX-BOLT-M12': 2500, 'ANCHOR-BOLT-16': 600, 'SS-SCREW-M4': 8000, 'SPR-WASHER-10': 6000, 'LOCK-NUT-M10': 3000, 'RIVET-4MM-PKT': 40,
    'BRG-6204': 260, 'BRG-6305': 120, 'BRG-NU208': 40, 'OIL-SEAL-35': 300, 'MOTOR-1HP': 30, 'MOTOR-3HP': 14, 'CABLE-CU-2.5': 18, 'CONTACTOR-25A': 50,
    'SWITCH-IP65': 40, 'LED-PANEL-40W': 25, 'CAP-25UF': 80, 'VFD-2.2KW': 1, 'MS-ROD-20': 1800, 'MS-SHEET-2MM': 2600, 'SS-SHEET-1.5': 500, 'ALU-BAR-25': 380,
    'CU-WIRE-ENAM': 60, 'HDPE-GRAN': 900, 'PAINT-GREY': 160, 'THINNER': 90, 'GREASE-EP2': 70, 'CARTON-L': 400, 'CARTON-S': 500, 'PALLET-WOOD': 60,
    'STRAP-ROLL': 12, 'BUBBLE-WRAP': 300, 'GLOVES-PR': 150, 'CUT-DISC-4': 220, 'WELD-ROD-315': 30, 'DRILL-10': 40, 'HELMET': 35,
    'PUMP-1HP': 14, 'PUMP-3HP': 6, 'FAN-IND-24': 9, 'GEARBOX-RS40': 4, 'ROLLER-60': 120 },
  PUNE: { 'PUMP-1HP': 10, 'PUMP-3HP': 5, 'FAN-IND-24': 8, 'PANEL-CTRL-A': 4, 'GEARBOX-RS40': 3, 'ROLLER-60': 60, 'CARTON-L': 100, 'PALLET-WOOD': 15, 'STRAP-ROLL': 4 },
  BLR: { 'BRG-6204': 60, 'BRG-6305': 30, 'OIL-SEAL-35': 80, 'HEX-BOLT-M10': 800, 'CONTACTOR-25A': 12, 'SWITCH-IP65': 10, 'GLOVES-PR': 40, 'HELMET': 12 },
}
