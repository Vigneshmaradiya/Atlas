// Sample data for the front-page preview only. Invented placeholders, not records and not a customer: the preview says so on screen.
export const SAMPLE_LABEL = 'Sample data, not your records'

export const KPIS = [
  { label: 'Awaiting approval', value: '7', tone: 'yellow' as const },
  { label: 'Ready to receive', value: '12', tone: 'white' as const },
  { label: 'Below reorder level', value: '4', tone: 'white' as const },
  { label: 'Sales orders to deliver', value: '9', tone: 'white' as const },
]
export const MOVES = { labels: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'], values: [14, 22, 18, 31, 27, 9, 12] }
export const ORDERS = [
  { label: 'Draft', value: 5, tone: 'muted' as const },
  { label: 'Approved', value: 9, tone: 'primary' as const },
  { label: 'Part received', value: 4, tone: 'warning' as const },
  { label: 'Received', value: 11, tone: 'success' as const },
]

export const STOCK = [
  { product: 'Sample item A', sku: 'SKU-001', warehouse: 'Main', onHand: '240', available: '210', tone: 'success' as const, state: 'In stock' },
  { product: 'Sample item B', sku: 'SKU-002', warehouse: 'Main', onHand: '18', available: '6', tone: 'warning' as const, state: 'Low' },
  { product: 'Sample item C', sku: 'SKU-003', warehouse: 'North', onHand: '0', available: '0', tone: 'destructive' as const, state: 'Out' },
  { product: 'Sample item D', sku: 'SKU-004', warehouse: 'North', onHand: '512', available: '480', tone: 'success' as const, state: 'In stock' },
]

export const TRIAL = [
  { code: '1000', name: 'Sample cash account', debit: '12,400.00', credit: '0.00' },
  { code: '1200', name: 'Sample inventory account', debit: '8,150.00', credit: '0.00' },
  { code: '2000', name: 'Sample payables account', debit: '0.00', credit: '9,300.00' },
  { code: '4000', name: 'Sample sales account', debit: '0.00', credit: '11,250.00' },
]

export const PRODUCTION = [
  { number: 'PRD-0001', product: 'Sample assembly X', sku: 'ASM-01', qty: '40', tone: 'info' as const, state: 'Released' },
  { number: 'PRD-0002', product: 'Sample assembly Y', sku: 'ASM-02', qty: '15', tone: 'warning' as const, state: 'Shortage' },
  { number: 'PRD-0003', product: 'Sample assembly X', sku: 'ASM-01', qty: '25', tone: 'success' as const, state: 'Completed' },
]
