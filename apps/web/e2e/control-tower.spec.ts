import { expect, test, type APIRequestContext } from '@playwright/test'
import { loginAs } from './auth.js'

test.describe.configure({ mode: 'serial' })

async function as(request: APIRequestContext, email: string, password: string) {
  const res = await request.post('/api/auth/login', { data: { email, password } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  return async (method: 'GET' | 'POST', path: string, data?: unknown, allow: number[] = []) => {
    const r = await request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}` } })
    if (!allow.includes(r.status())) expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBeTruthy()
    return r.ok() ? await r.json() : r.status()
  }
}

test('the control tower figures follow posted entries and tie to profit and loss', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)
  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = await alice('GET', `/fiscal-periods?company_id=${co.id}`)
  const open = (Array.isArray(periods) ? periods : periods.items ?? []).some((p: any) => p.start_date <= today && p.end_date >= today && !p.closed)
  if (!open) await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-${Date.now()}`, start_date: `${today.slice(0, 4)}-01-01`, end_date: `${today.slice(0, 4)}-12-31` }, [409, 422, 500]) // 500: a parallel spec created the same period a moment earlier
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id

  const before = await alice('GET', `/control-tower/money?company_id=${co.id}`)
  const e = await alice('POST', '/journal-entries', { company_id: co.id, entry_date: today, currency: before.currency, memo: 'tower e2e', lines: [{ account_id: id('1100'), debit: '1000', credit: '0' }, { account_id: id('4100'), debit: '0', credit: '1000' }] })
  await carol('POST', `/journal-entries/${e.header.id}/post`)
  const after = await alice('GET', `/control-tower/money?company_id=${co.id}`)
  // >=: other specs post invoices at the same time
  expect(Number(after.revenue.value) - Number(before.revenue.value)).toBeGreaterThanOrEqual(1000 - 1e-6)
  expect(after.months).toHaveLength(12)
  const thisMonth = after.months.at(-1)
  expect(Number(thisMonth.revenue)).toBeGreaterThanOrEqual(1000)
  // The tile is the same number the profit and loss shows for the same 30 days.
  const from = new Date(Date.now() - 29 * 86_400_000).toISOString().slice(0, 10)
  await expect.poll(async () => {
    const [pl, t] = [await alice('GET', `/profit-loss?company_id=${co.id}&from=${from}&to=${today}`), await alice('GET', `/control-tower/money?company_id=${co.id}`)]
    return Number(pl.revenue.amount) - Number(t.revenue.value)
  }).toBeCloseTo(0, 4)
  expect((await alice('GET', '/control-tower/control')).integrity.chains).toBeGreaterThan(0)

  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/control-tower')
  await expect(page.getByRole('heading', { name: 'Control tower' })).toBeVisible()
  await expect(page.getByRole('link', { name: /Revenue, last 30 days/ })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Ledger integrity' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Recent activity' })).toBeVisible()
  // Nothing spills sideways on a phone.
  await page.setViewportSize({ width: 390, height: 900 })
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
})

test('a person without audit access sees no control tower', async ({ browser, request }) => {
  const bob = await as(request, 'bob@globex.test', 'bob-dev')
  expect(await bob('GET', '/control-tower/control', undefined, [403])).toBe(403)
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Control tower' })).toHaveCount(0)
})
