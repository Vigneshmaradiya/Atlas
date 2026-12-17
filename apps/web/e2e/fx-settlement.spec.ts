import { expect, test, type APIRequestContext } from '@playwright/test'
import { loginAs, pick } from './auth.js'

// Realised exchange difference (ADR 0062). Shares the chart, the period and the finance settings with the other finance specs.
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

test('paying a dollar invoice at a new rate previews the exchange loss, and posting books it', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)
  const year = today.slice(0, 4)
  const day = `${year}-03-04` // a day no other spec posts on
  const stamp = `${Date.now()}`.slice(-8)

  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = rows(await alice('GET', `/fiscal-periods?company_id=${co.id}`))
  if (!periods.some((p: any) => p.start_date <= day && p.end_date >= day && !p.closed)) {
    await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-fx-${stamp}`, start_date: `${year}-01-01`, end_date: `${year}-12-31` }, [409, 422, 500])
  }
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id
  const s = await alice('GET', `/finance/account-settings?company_id=${co.id}`)
  await alice('PUT', '/finance/account-settings', {
    ...s, company_id: co.id,
    payable_account_id: s.payable_account_id ?? id('2100'), grni_account_id: s.grni_account_id ?? id('2100'),
    expense_account_id: s.expense_account_id ?? id('5100'), bank_account_id: s.bank_account_id ?? id('1100'),
    fx_gain_account_id: id('4100'), fx_loss_account_id: id('5200'),
  })
  const base = (await alice('GET', `/profit-loss?company_id=${co.id}&from=${day}&to=${day}`)).currency as string
  await alice('POST', '/currencies/rates', { from_currency: 'USD', to_currency: base, rate: '84.20', rate_date: day })

  // 10 x 10.00 = 100.00 USD ordered, received and invoiced at 83.50.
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
  await carol('POST', `/purchase-orders/${poId}/receipts`, { lines: [{ purchase_order_line_id: lineId, quantity: '10' }] }, [], { 'Idempotency-Key': `fx-${stamp}` })
  const inv = await alice('POST', '/supplier-invoices', {
    purchase_order_id: poId, supplier_invoice_number: `FX-${stamp}`, invoice_date: today, due_date: today, exchange_rate: '83.50',
    lines: [{ po_line_no: 1, quantity: '10', unit_price: '10' }],
  })
  const posted = await carol('POST', `/supplier-invoices/${inv.header.id}/post`, {})
  const number: string = posted.header.number

  // The form shows the difference before anything is saved: 100.00 USD booked at 83.50, paid at 84.20.
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/supplier-payments')
  await pick(page, 'Supplier', supplier.name)
  await page.getByLabel('Payment date').fill(day)
  await page.getByLabel(`Amount for ${number}`).fill('100.00')
  const preview = page.getByRole('status', { name: 'Exchange difference' })
  await expect(preview).toContainText(/Booked at 83\.5, paid at 84\.2: exchange loss .*70\.00/)
  await page.getByLabel('Reference').fill(`fx-${stamp}`)
  await page.getByRole('button', { name: 'Save draft payment' }).click()

  // Another person posts it; the entry carries the loss on the exchange loss account.
  const carolPage = await loginAs(browser, 'carol', 'carol-dev')
  await carolPage.goto('/supplier-payments')
  const row = carolPage.getByRole('row').filter({ hasText: `fx-${stamp}` })
  await row.getByRole('button', { name: /Post payment DRAFT-/ }).click()
  await expect(row.getByText('Posted')).toBeVisible()
  const payment = rows(await alice('GET', `/supplier-payments?company_id=${co.id}&status=posted`)).find((p: any) => p.reference === `fx-${stamp}`)
  const entry = await alice('GET', `/journal-entries/${payment.journal_entry_id}`)
  const loss = entry.lines.find((l: any) => l.account_id === id('5200'))
  expect(Number(loss.debit)).toBe(70)
  const debit = entry.lines.reduce((n: number, l: any) => n + Number(l.debit), 0)
  const credit = entry.lines.reduce((n: number, l: any) => n + Number(l.credit), 0)
  expect([debit, credit]).toEqual([8420, 8420])
  await page.context().close()
  await carolPage.context().close()
})
