import { expect, test, type APIRequestContext } from '@playwright/test'
import { loginAs } from './auth.js'

// Shares the chart and the fiscal period with the other finance specs.
test.describe.configure({ mode: 'serial' })

async function as(request: APIRequestContext, email: string, password: string) {
  const res = await request.post('/api/auth/login', { data: { email, password } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  return async (method: 'GET' | 'POST' | 'PUT', path: string, data?: unknown, allow: number[] = []) => {
    const r = await request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}` } })
    if (!allow.includes(r.status())) expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBeTruthy()
    return r.ok() ? await r.json() : null
  }
}

test('cash flow reconciles and budget vs actual colours an overspend, both drilling to the lines', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)
  const year = today.slice(0, 4)
  const day = `${year}-03-03` // a day no other spec posts on

  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = await alice('GET', `/fiscal-periods?company_id=${co.id}`)
  const open = (Array.isArray(periods) ? periods : periods.items ?? []).some((p: any) => p.start_date <= day && p.end_date >= day && !p.closed)
  if (!open) await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-cf-${Date.now()}`, start_date: `${year}-01-01`, end_date: `${year}-12-31` }, [409, 422, 500])
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id

  // Cash is the bank account of Finance settings: take the chosen one, or choose 1100.
  const s = await alice('GET', `/finance/account-settings?company_id=${co.id}`)
  if (!s.bank_account_id) await alice('PUT', '/finance/account-settings', { ...s, company_id: co.id, bank_account_id: id('1100') })
  const bank = s.bank_account_id ?? id('1100')

  const stamp = `${Date.now()}`.slice(-6)
  const centre = await alice('POST', '/cost-centres', { company_id: co.id, code: `CF${stamp}`, name: `Cash flow e2e ${stamp}` })
  const currency = (await alice('GET', `/profit-loss?company_id=${co.id}&from=${day}&to=${day}`)).currency
  const post = async (lines: unknown[]) => {
    const e = await alice('POST', '/journal-entries', { company_id: co.id, entry_date: day, currency, memo: 'cash flow e2e', lines })
    await carol('POST', `/journal-entries/${e.header.id}/post`)
  }
  // Capital 1000, a sale of 300 on credit, 100 of expense on the cost centre paid from cash.
  await post([{ account_id: bank, debit: '1000', credit: '0' }, { account_id: id('3100'), debit: '0', credit: '1000' }])
  await post([{ account_id: id('1200'), debit: '300', credit: '0' }, { account_id: id('4100'), debit: '0', credit: '300' }])
  await post([{ account_id: id('5200'), debit: '100', credit: '0', cost_centre_id: centre.id }, { account_id: bank, debit: '0', credit: '100' }])
  await alice('POST', '/budgets', { company_id: co.id, cost_centre_id: centre.id, fiscal_year: Number(year), currency, lines: [{ account_id: id('5200'), amount: '1200' }] })

  const cf = await alice('GET', `/cash-flow?company_id=${co.id}&from=${day}&to=${day}`)
  expect(Number(cf.net_movement.amount)).toBeCloseTo(900, 6)
  expect(Number(cf.difference.amount)).toBe(0)

  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/cash-flow')
  await page.getByLabel('From', { exact: true }).fill(day)
  await page.getByLabel('To', { exact: true }).fill(day)
  await expect(page.getByRole('heading', { name: /Cash flow in/ })).toBeVisible()
  await expect(page.getByRole('row', { name: /Net movement in cash/ })).toContainText('900.00')
  await expect(page.getByRole('row', { name: /Net cash from operating activities/ })).toContainText('(100.00)')
  await expect(page.getByRole('row', { name: /Check: opening cash plus net movement equals closing cash/ })).toBeVisible()
  await page.getByRole('combobox', { name: 'Compare with' }).click()
  await page.getByRole('option', { name: 'Previous period' }).click()
  await expect(page.getByRole('columnheader', { name: 'Comparison' })).toBeVisible()
  await page.getByRole('link', { name: /1200/ }).click()
  await expect(page.getByRole('heading', { name: 'Account lines' })).toBeVisible()
  await expect(page.getByText('300.00').first()).toBeVisible()

  // Budget vs actual: the year, then 1 to 15 March where 100 against 48.39 is an overspend.
  await page.goto('/budget-variance')
  await page.getByRole('combobox', { name: 'Cost centre' }).click()
  await page.getByRole('option', { name: new RegExp(`CF${stamp}`) }).click()
  const row = page.getByRole('row').filter({ hasText: `CF${stamp}` })
  await expect(row).toContainText('1,200.00')
  await expect(row).toContainText('1,100.00')
  await expect(row).toContainText('91.67%')
  await expect(row).toContainText('Under')
  await page.getByLabel('From', { exact: true }).fill(`${year}-03-01`)
  await page.getByLabel('To', { exact: true }).fill(`${year}-03-15`)
  await expect(row).toContainText('48.39')
  await expect(row).toContainText('(51.61)')
  await expect(row).toContainText('(106.67%)')
  await expect(row).toContainText('Over')
  await expect(row.locator('.text-destructive').first()).toBeVisible()
  await row.getByRole('link', { name: /Lines of 5200/ }).click()
  await expect(page.getByRole('heading', { name: 'Account lines' })).toBeVisible()
  await expect(page.getByText('Only lines booked on one cost centre')).toBeVisible()
  await expect(page.getByText('100.00').first()).toBeVisible()
})
