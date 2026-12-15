import { expect, test, type APIRequestContext } from '@playwright/test'
import { loginAs } from './auth.js'

// Shares the chart and fiscal period with the other finance specs.
test.describe.configure({ mode: 'serial' })

/** A signed-in person's API calls (their own bearer token), like the web app. */
async function as(request: APIRequestContext, email: string, password: string) {
  const res = await request.post('/api/auth/login', { data: { email, password } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  return async (method: 'GET' | 'POST', path: string, data?: unknown, allow: number[] = []) => {
    const r = await request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}` } })
    if (!allow.includes(r.status())) expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBeTruthy()
    return r.ok() ? await r.json() : null
  }
}

const money = (n: number) => n.toLocaleString('en-IN', { minimumFractionDigits: 2, maximumFractionDigits: 2 })

test('posted entries show on profit and loss and the balance sheet, which balances, and drill down to their lines', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)

  // Setup: starter chart and a period covering today, unless they exist.
  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = await alice('GET', `/fiscal-periods?company_id=${co.id}`)
  const open = (Array.isArray(periods) ? periods : periods.items ?? []).some((p: any) => p.start_date <= today && p.end_date >= today && !p.closed)
  if (!open) await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-${Date.now()}`, start_date: `${today.slice(0, 4)}-01-01`, end_date: `${today.slice(0, 4)}-12-31` }, [409, 422, 500]) // 500: a parallel spec created the same period a moment earlier
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id

  const q = `company_id=${co.id}&from=${today}&to=${today}`
  const before = await alice('GET', `/profit-loss?${q}`)

  // Alice drafts, Carol posts: cash sale 1234.56, rent 234.56 paid in cash.
  const post = async (lines: unknown[]) => {
    const e = await alice('POST', '/journal-entries', { company_id: co.id, entry_date: today, currency: before.currency, memo: 'statements e2e', lines })
    await carol('POST', `/journal-entries/${e.header.id}/post`)
    return e.header.id as string
  }
  await post([{ account_id: id('1100'), debit: '1234.56', credit: '0' }, { account_id: id('4100'), debit: '0', credit: '1234.56' }])
  await post([{ account_id: id('5200'), debit: '234.56', credit: '0' }, { account_id: id('1100'), debit: '0', credit: '234.56' }])
  // A draft that nobody posts must not appear.
  await alice('POST', '/journal-entries', { company_id: co.id, entry_date: today, currency: before.currency, lines: [{ account_id: id('1100'), debit: '999', credit: '0' }, { account_id: id('4100'), debit: '0', credit: '999' }] })

  const after = await alice('GET', `/profit-loss?${q}`)
  // >=: other specs post invoices at the same time
  expect(Number(after.revenue.amount) - Number(before.revenue.amount)).toBeGreaterThanOrEqual(1234.56 - 1e-6)
  expect(Number(after.net_result.amount) - Number(before.net_result.amount)).toBeGreaterThanOrEqual(1000 - 1e-6)

  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/profit-loss')
  await page.getByLabel('From', { exact: true }).fill(today)
  await page.getByLabel('To', { exact: true }).fill(today)
  await expect(page.getByRole('heading', { name: /Profit and loss in/ })).toBeVisible()
  await expect(page.getByRole('row', { name: /Net result/ })).toContainText(money(Number(after.net_result.amount)))
  await expect(page.getByRole('row', { name: /4100 Sales/ })).toContainText(money(Number(after.revenue.amount)))

  // Drill-down: Sales opens its lines, which include the entry above.
  await page.getByRole('link', { name: /4100 Sales/ }).click()
  await expect(page.getByRole('heading', { name: 'Account lines' })).toBeVisible()
  await expect(page.getByText('1,234.56').first()).toBeVisible()

  // Balance sheet: assets equal liabilities plus equity.
  await page.goto('/balance-sheet')
  await expect(page.getByRole('heading', { name: /Balance sheet in/ })).toBeVisible()
  await expect(page.getByRole('row', { name: /Check: balanced/ })).toBeVisible()
  const bs = await alice('GET', `/balance-sheet?company_id=${co.id}&as_of=${today}`)
  expect(Number(bs.difference.amount)).toBe(0)

  // A comparison column and the CSV export.
  await page.getByRole('combobox', { name: 'Compare with' }).click()
  await page.getByRole('option', { name: 'One year earlier' }).click()
  await expect(page.getByRole('columnheader', { name: 'Comparison' })).toBeVisible()
  const dl = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Export CSV' }).click()
  expect((await dl).suggestedFilename()).toBe(`balance-sheet-${today}.csv`)
})

test('a period with nothing posted says so and links to journal entries', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/profit-loss')
  await page.getByLabel('From', { exact: true }).fill('1990-01-01')
  await page.getByLabel('To', { exact: true }).fill('1990-01-31')
  await expect(page.getByText('No posted entries in this period')).toBeVisible()
  await page.getByRole('link', { name: 'Journal entries' }).first().click()
  await expect(page).toHaveURL(/journal-entries/)
})
