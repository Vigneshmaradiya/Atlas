// Money and quantities arrive from the API as exact decimal strings. They are only formatted here, never added up.
const money = (currency: string) => new Intl.NumberFormat('en-IN', { style: 'currency', currency, minimumFractionDigits: 2 })

/** "₹1,23,456.78" from an API decimal string. Falls back to the raw text if it is not a number. */
export function formatMoney(value: string, currency = 'INR'): string {
  const n = Number(value)
  return Number.isFinite(n) ? money(currency).format(n) : value
}

export const formatDate = (iso: string) => new Date(iso).toLocaleDateString('en-IN', { day: '2-digit', month: 'short', year: 'numeric' })
export const formatDateTime = (iso: string) =>
  new Date(iso).toLocaleString('en-IN', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' })
