// Static demo content: all names are fictional. Amounts are INR unless a document says otherwise.
import { TODAY, addDays, rnd } from './lib.mjs'

export const COMPANY = 'Acme Manufacturing Pvt Ltd'
export const COMPANY2 = 'Acme Overseas Exports Inc'

// Indian-style fiscal years (April to March) so the numbers read JE-2026-27-000001. Both stay open.
export const FISCAL_YEARS = [
  { label: '2025-26', start_date: '2025-04-01', end_date: '2026-03-31' },
  { label: '2026-27', start_date: '2026-04-01', end_date: '2027-03-31' },
]

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
/** Monthly periods from the first of `from` to the first of `to` inclusive. */
export function monthlyPeriods(from, to) {
  const out = []
  let [y, m] = from.split('-').map(Number)
  const [ty, tm] = to.split('-').map(Number)
  while (y < ty || (y === ty && m <= tm)) {
    const start = `${y}-${String(m).padStart(2, '0')}-01`
    const end = new Date(Date.UTC(y, m, 0)).toISOString().slice(0, 10)
    out.push({ name: `${MONTHS[m - 1]} ${y}`, start_date: start, end_date: end })
    m++; if (m > 12) { m = 1; y++ }
  }
  return out
}

/** Weekly reference rates (1 USD / 1 EUR in INR) from late Nov 2025 to today: a slow drift with small noise. */
export function weeklyRates() {
  const out = []
  let usd = 85.4, eur = 92.1
  for (let d = '2025-11-24'; d <= TODAY; d = addDays(d, 7)) {
    usd += 0.12 + (rnd() - 0.5) * 0.5
    eur += 0.09 + (rnd() - 0.5) * 0.7
    out.push({ from_currency: 'USD', to_currency: 'INR', rate: usd.toFixed(4), rate_date: d })
    out.push({ from_currency: 'EUR', to_currency: 'INR', rate: eur.toFixed(4), rate_date: d })
  }
  return out
}

// Accounts added to the starter chart (13 accounts). `parent` is a header account of the starter chart; `cc` makes a cost centre mandatory.
export const EXTRA_ACCOUNTS = [
  { code: '1110', name: 'Petty cash', type: 'asset', parent: '1000' },
  { code: '1400', name: 'GST input credit', type: 'asset', parent: '1000' },
  { code: '1500', name: 'Plant and machinery', type: 'asset', parent: '1000' },
  { code: '1600', name: 'Security deposits', type: 'asset', parent: '1000' },
  { code: '2150', name: 'Goods received not invoiced (GRNI)', type: 'liability', parent: '2000' },
  { code: '2200', name: 'GST output payable', type: 'liability', parent: '2000' },
  { code: '2300', name: 'Salaries payable', type: 'liability', parent: '2000' },
  { code: '2400', name: 'Term loan', type: 'liability', parent: '2000' },
  { code: '3200', name: 'Retained earnings', type: 'equity', parent: '3000' },
  { code: '4200', name: 'Service income', type: 'income', parent: '4000' },
  { code: '4300', name: 'Other income and exchange gain', type: 'income', parent: '4000' },
  { code: '5300', name: 'Salaries and wages', type: 'expense', parent: '5000', cc: true },
  { code: '5400', name: 'Rent and facilities', type: 'expense', parent: '5000', cc: true },
  { code: '5500', name: 'Freight and logistics', type: 'expense', parent: '5000' },
  { code: '5600', name: 'Power and utilities', type: 'expense', parent: '5000', cc: true },
  { code: '5700', name: 'Depreciation', type: 'expense', parent: '5000' },
  { code: '5800', name: 'Bank charges and interest', type: 'expense', parent: '5000' },
  { code: '5900', name: 'Exchange loss', type: 'expense', parent: '5000' },
  { code: '5950', name: 'Marketing and travel', type: 'expense', parent: '5000', cc: true },
]

// Indian GST rates as examples only (not tax advice); the account each posts to is set per company.
export const TAX_CODES = [
  { code: 'GST18-OUT', name: 'GST 18% (sales)', rate: '18', kind: 'output', price_inclusive: false },
  { code: 'GST18-IN', name: 'GST 18% (purchases)', rate: '18', kind: 'input', price_inclusive: false },
  { code: 'GST12-OUT', name: 'GST 12% (sales)', rate: '12', kind: 'output', price_inclusive: false },
  { code: 'GST12-IN', name: 'GST 12% (purchases)', rate: '12', kind: 'input', price_inclusive: false },
  { code: 'GST5-OUT', name: 'GST 5% (sales)', rate: '5', kind: 'output', price_inclusive: false },
  { code: 'GST5-IN', name: 'GST 5% (purchases)', rate: '5', kind: 'input', price_inclusive: false },
]

export const COST_CENTRES = [
  { code: 'PROD', name: 'Production' },
  { code: 'SALES', name: 'Sales and marketing' },
  { code: 'ADMIN', name: 'Administration' },
  { code: 'LOG', name: 'Logistics and stores' },
  { code: 'RND', name: 'Research and development' },
]
