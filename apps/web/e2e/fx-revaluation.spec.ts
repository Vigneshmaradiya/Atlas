import { expect, test, type APIRequestContext } from '@playwright/test'
import { loginAs } from './auth.js'

// Month-end revaluation (ADR 0062). Shares the chart, the period and the finance settings with the other finance specs.
test.describe.configure({ mode: 'serial' })

async function as(request: APIRequestContext, email: string, password: string) {
  const res = await request.post('/api/auth/login', { data: { email, password } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  return async (method: 'GET' | 'POST' | 'PUT', path: string, data?: unknown, allow: number[] = [], headers: Record<string, string> = {}) => {
    const r = await request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}`, ...headers } })
    if (!allow.includes(r.status())) expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBeTruthy()
    return r.ok() ? await r.json() : null
  }
}
const rows = (x: any): any[] => (Array.isArray(x) ? x : x.items ?? [])

test('month-end revaluation previews the unrealised loss, posts one entry and reverses it the next day', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)
  const year = today.slice(0, 4)
  const invoiceDay = `${year}-03-05`
  const day = `${year}-03-06` // no other spec posts on these days
  const next = `${year}-03-07`
  const stamp = `${Date.now()}`.slice(-8)

  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = rows(await alice('GET', `/fiscal-periods?company_id=${co.id}`))
  if (!periods.some((p: any) => p.start_date <= day && p.end_date >= next && !p.closed)) {
    await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-rv-${stamp}`, start_date: `${year}-01-01`, end_date: `${year}-12-31` }, [409, 422, 500])
  }
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id
  const s = await alice('GET', `/finance/account-settings?company_id=${co.id}`)
  await alice('PUT', '/finance/account-settings', {
    ...s, company_id: co.id,
    payable_account_id: s.payable_account_id ?? id('2100'), grni_account_id: s.grni_account_id ?? id('2100'),
    expense_account_id: s.expense_account_id ?? id('5100'), bank_account_id: s.bank_account_id ?? id('1100'),
    receivable_account_id: s.receivable_account_id ?? id('1200'), revenue_account_id: s.revenue_account_id ?? id('4100'),
    fx_gain_account_id: id('4100'), fx_loss_account_id: id('5200'),
  })
  const base = (await alice('GET', `/profit-loss?company_id=${co.id}&from=${day}&to=${day}`)).currency as string
  await alice('POST', '/currencies/rates', { from_currency: 'USD', to_currency: base, rate: '85.00', rate_date: day })

  // A 100.00 USD supplier invoice booked at 83.50 and still open.
  const supplier = rows(await alice('GET', '/suppliers')).find((x: any) => x.active)
  const warehouse = rows(await alice('GET', '/warehouses'))[0]
  const product = rows(await alice('GET', '/products'))[0]
  const po = await alice('POST', '/purchase-orders', {
    supplier_id: supplier.id, warehouse_id: warehouse.id, currency: 'USD', exchange_rate: '83.50',
    lines: [{ product_id: product.id, quantity: '10', unit_price: '10' }],
  })
  const poId = po.header?.id ?? po.id
  await carol('POST', `/purchase-orders/${poId}/approve`)
  const lineId = (po.lines ?? (await alice('GET', `/purchase-orders/${poId}`)).lines)[0].id
  await carol('POST', `/purchase-orders/${poId}/receipts`, { lines: [{ purchase_order_line_id: lineId, quantity: '10' }] }, [], { 'Idempotency-Key': `rv-${stamp}` })
  const inv = await alice('POST', '/supplier-invoices', {
    purchase_order_id: poId, supplier_invoice_number: `RV-${stamp}`, invoice_date: invoiceDay, due_date: invoiceDay, exchange_rate: '83.50',
    lines: [{ po_line_no: 1, quantity: '10', unit_price: '10' }],
  })
  await carol('POST', `/supplier-invoices/${inv.header.id}/post`, {})

  // The preview lists it: 8,350.00 booked, 8,500.00 now, a loss of 150.00. Nothing is posted by looking.
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/revaluation')
  await page.getByLabel('As of').fill(day)
  await expect(page.getByRole('row', { name: /RV-|SI-/ }).first()).toBeVisible()
  await expect(page.getByTestId('reval-total')).toContainText('150.00')
  expect((await alice('GET', `/fx/revaluation-preview?company_id=${co.id}&as_of=${day}`)).already_posted).toBeNull()

  await page.getByRole('button', { name: 'Post revaluation' }).click()
  await expect(page.getByText(/This day was already revalued/)).toBeVisible()
  await expect(page.getByRole('button', { name: 'Post revaluation' })).toBeDisabled()

  // One entry that day and its exact reversal the next day.
  const pv = await alice('GET', `/fx/revaluation-preview?company_id=${co.id}&as_of=${day}`)
  const entry = await alice('GET', `/journal-entries/${pv.already_posted}`)
  expect(entry.header.entry_date).toBe(day)
  expect(entry.header.reversed_by_id).not.toBeNull()
  const rev = await alice('GET', `/journal-entries/${entry.header.reversed_by_id}`)
  expect(rev.header.entry_date).toBe(next)
  const net = (lines: any[]) => lines.reduce((n, l) => n + Number(l.debit) - Number(l.credit), 0)
  expect(net(entry.lines) + net(rev.lines)).toBe(0)
  const loss = entry.lines.find((l: any) => l.account_id === id('5200'))
  expect(Number(loss.debit)).toBe(150)
  await page.context().close()
})
