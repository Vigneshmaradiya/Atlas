// Money and quantities arrive from the API as exact decimal strings. They are only formatted here, never added up.
// ISO 4217 minor units, the same numbers the server rounds to (JPY 0, EUR 2, KWD 3). Every other currency has 2.
const ZERO_DECIMALS = new Set(['BIF', 'CLP', 'DJF', 'GNF', 'ISK', 'JPY', 'KMF', 'KRW', 'PYG', 'RWF', 'UGX', 'VND', 'VUV', 'XAF', 'XOF', 'XPF'])
const THREE_DECIMALS = new Set(['BHD', 'IQD', 'JOD', 'KWD', 'LYD', 'OMR', 'TND'])
export const minorUnits = (currency: string) => (ZERO_DECIMALS.has(currency) ? 0 : THREE_DECIMALS.has(currency) ? 3 : 2)

const formatters = new Map<string, Intl.NumberFormat>()
const money = (currency: string) => {
  let f = formatters.get(currency)
  if (!f) {
    const d = minorUnits(currency)
    try { f = new Intl.NumberFormat('en-IN', { style: 'currency', currency, minimumFractionDigits: d, maximumFractionDigits: d }) } catch { f = new Intl.NumberFormat('en-IN', { minimumFractionDigits: d, maximumFractionDigits: d }) }
    formatters.set(currency, f)
  }
  return f
}

/** "₹1,23,456.78" from an API decimal string, with the currency's own decimals (JPY 0, KWD 3). Falls back to the raw text if it is not a number. */
export function formatMoney(value: string, currency = 'INR'): string {
  const n = Number(value)
  return Number.isFinite(n) ? money(currency).format(n) : value
}

/** An exchange rate as the server sent it, without trailing zeros: "92.4251". */
export const formatRate = (rate: string) => (Number.isFinite(Number(rate)) ? String(Number(rate)) : rate)

export const formatDate = (iso: string) => new Date(iso).toLocaleDateString('en-IN', { day: '2-digit', month: 'short', year: 'numeric' })
export const formatDateTime = (iso: string) =>
  new Date(iso).toLocaleString('en-IN', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' })

/** 86,00,000 as "86L", 8.6 crore as "8.6Cr" (Indian grouping); small numbers stay whole and grouped. Keeps big figures inside a tile or a chart axis. */
export const compactNumber = (n: number) => n.toLocaleString('en-IN', { notation: 'compact', maximumFractionDigits: 1 })

/** A money figure for a key-figure tile: full and grouped up to 99,999.99, then compact with the currency symbol ("₹8.6Cr"). The exact value belongs in a title. */
export function compactMoney(value: string, currency = 'INR'): string {
  const n = Number(value)
  if (!Number.isFinite(n)) return value
  if (Math.abs(n) < 100_000) return formatMoney(value, currency)
  const sym = (money(currency).formatToParts(0).find((p) => p.type === 'currency')?.value ?? '')
  return `${n < 0 ? '-' : ''}${sym}${compactNumber(Math.abs(n))}`
}

const qty = new Intl.NumberFormat('en-IN', { maximumFractionDigits: 4 })
const amount = new Intl.NumberFormat('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
const plain = /^(-?\d+(?:\.\d+)?)(\s.*)?$/

/** A quantity grouped the Indian way, at most 4 decimals, no trailing zeros: "7,876,800.69" becomes "78,76,800.69". A trailing unit ("12.5000 KG") is kept. */
export function formatQty(value: string | number): string {
  const m = plain.exec(String(value))
  return m ? qty.format(Number(m[1])) + (m[2] ?? '') : String(value)
}

/** A bare amount (no currency symbol) with 2 decimals, grouped: "78,77,715.02". */
export function formatAmount(value: string | number): string {
  const m = plain.exec(String(value))
  return m ? amount.format(Number(m[1])) + (m[2] ?? '') : String(value)
}
