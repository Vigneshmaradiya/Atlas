import { expect, test, type APIRequestContext, type Page } from '@playwright/test'
import { addUser, chooseOwnPassword, loginAs, submitSignIn } from './auth.js'

// One search box for everything: records from the server, pages, settings and help from the local index.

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

const palette = (p: Page) => p.getByRole('combobox', { name: 'Search pages and documents' })
async function search(p: Page, text: string) {
  await p.keyboard.press('Control+k')
  await palette(p).fill(text)
}

test('settings are found by what they do and opening one lands on it, highlighted', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  const settings = admin.getByRole('group', { name: /^Settings/ })

  await search(admin, 'smtp')
  await expect(admin.getByRole('group', { name: /^Settings, \d+$/ })).toBeVisible() // the heading carries the count
  await settings.getByRole('option', { name: /SMTP server/ }).click()
  await expect(admin).toHaveURL(/\/email#em-host$/)
  await expect(admin.getByLabel('Server')).toBeVisible()
  await expect(admin.locator('.search-highlight')).toBeVisible()

  await search(admin, 'api key')
  await admin.getByRole('option', { name: /AI API key/ }).click()
  await expect(admin).toHaveURL(/\/ai#ai-secret$/)
  await expect(admin.locator('#ai-secret')).toBeVisible()

  // A switch on a page: found by its own words, not only by the page's.
  await search(admin, 'e-mail documents')
  await admin.getByRole('option', { name: /Allow people to e-mail documents/ }).click()
  await expect(admin).toHaveURL(/\/email#em-enabled$/)
  await expect(admin.getByRole('switch', { name: /Allow people to e-mail documents/ })).toBeVisible()

  // Settings that are a choice run at once.
  await search(admin, 'dark mode')
  await admin.getByRole('option', { name: /Dark mode/ }).click()
  await expect(admin.locator('html')).toHaveAttribute('data-theme', 'dark')
  await search(admin, 'password')
  await admin.getByRole('option', { name: 'Change password' }).click()
  await expect(admin).toHaveURL(/\/account#pw-h$/)
  await expect(admin.getByRole('heading', { name: 'Change password' })).toBeVisible()
  await admin.context().close()
})

test('help topics are found, the arrow keys cross groups, and nothing found offers suggestions', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  await search(admin, 'webhook')
  const help = admin.getByRole('group', { name: /^Help/ })
  await expect(help.getByRole('option', { name: /Webhooks/ })).toBeVisible()
  await expect(admin.getByRole('status')).toContainText(/\d+ results?/)
  // Down to the very last row (a different group from the first) and Enter opens it.
  const options = admin.getByRole('option')
  const count = await options.count()
  expect(count).toBeGreaterThan(1)
  for (let i = 1; i < count; i++) await admin.keyboard.press('ArrowDown')
  await expect(options.last()).toHaveAttribute('aria-selected', 'true')
  await admin.keyboard.press('Enter')
  await expect(admin).toHaveURL(/\/help#help-webhooks$/)
  await expect(admin.locator('#help-webhooks')).toBeVisible()

  await search(admin, 'qqqzzzxx')
  await expect(admin.getByText(/Nothing found for/)).toBeVisible()
  await admin.getByRole('button', { name: 'smtp' }).click()
  await expect(admin.getByRole('option', { name: /SMTP server/ })).toBeVisible()
  await admin.context().close()
})

test('documents are found by number and people by name, and people only by someone who may list users', async ({ browser, request }) => {
  const alice = await as(request, 'alice@acme.test', 'alice-dev')
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const today = new Date().toISOString().slice(0, 10)
  const co = (await alice('GET', '/companies'))[0]
  await alice('POST', '/accounts/template', { company_id: co.id }, [409])
  const periods = await alice('GET', `/fiscal-periods?company_id=${co.id}`)
  const open = (Array.isArray(periods) ? periods : periods.items ?? []).some((p: any) => p.start_date <= today && p.end_date >= today && !p.closed)
  if (!open) await alice('POST', '/fiscal-periods', { company_id: co.id, name: `e2e-s-${Date.now()}`, start_date: `${today.slice(0, 4)}-01-01`, end_date: `${today.slice(0, 4)}-12-31` }, [409, 422, 500])
  const accts: any[] = await alice('GET', `/accounts?company_id=${co.id}`)
  const id = (code: string) => accts.find((a) => a.code === code).id
  const e = await alice('POST', '/journal-entries', { company_id: co.id, entry_date: today, currency: (await alice('GET', `/profit-loss?company_id=${co.id}&from=${today}&to=${today}`)).currency, memo: 'search e2e', lines: [{ account_id: id('1100'), debit: '12.34', credit: '0' }, { account_id: id('4100'), debit: '0', credit: '12.34' }] })
  await carol('POST', `/journal-entries/${e.header.id}/post`)
  const journal: string = (await carol('GET', `/journal-entries/${e.header.id}`)).header.number

  const admin = await loginAs(browser, 'carol', 'carol-dev')
  await search(admin, journal)
  await expect(admin.getByRole('group', { name: /^Journals/ }).getByRole('option', { name: new RegExp(journal) })).toBeVisible()
  await admin.keyboard.press('Enter')
  await expect(admin.getByRole('heading', { name: new RegExp(journal) })).toBeVisible()

  // A customer invoice by its number (needs one from the finance spec; an empty database has none).
  const invoices: any[] = await carol('GET', '/customer-invoices')
  const posted = (Array.isArray(invoices) ? invoices : (invoices as any).items ?? []).find((i: any) => /^CI-/.test(i.number))
  if (posted) {
    await search(admin, posted.number)
    await admin.getByRole('group', { name: /^Customer invoices/ }).getByRole('option', { name: new RegExp(posted.number) }).click()
    await expect(admin.getByRole('heading', { name: new RegExp(posted.number) })).toBeVisible()
  }

  // A person: found by name by an administrator, never by someone without the permission.
  const name = `Quillon${Date.now()}`
  const password = await addUser(admin, `${name} Tester`, `${name.toLowerCase()}@acme.test`)
  await search(admin, name)
  await admin.getByRole('group', { name: /^People/ }).getByRole('option', { name: new RegExp(name) }).click()
  await expect(admin).toHaveURL(/\/users$/)

  const ctx = await browser.newContext()
  await ctx.addInitScript(() => { localStorage.setItem('atlas.nav', JSON.stringify({ '*': true })); localStorage.setItem('atlas.space', 'all') })
  const viewer = await ctx.newPage()
  await viewer.goto('/')
  await viewer.getByRole('button', { name: 'Sign in' }).click()
  await submitSignIn(viewer, `${name.toLowerCase()}@acme.test`, password)
  await chooseOwnPassword(viewer, 'Viewer-new-pass-1!')
  await expect(viewer.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  await search(viewer, name)
  await expect(viewer.getByText(/Nothing found for/)).toBeVisible()
  await expect(viewer.getByRole('group', { name: /^People/ })).toHaveCount(0)
  // Settings of a page they may not open are not offered either.
  await palette(viewer).fill('smtp')
  await expect(viewer.getByText(/Nothing found for/)).toBeVisible()
  await ctx.close()
  await admin.context().close()
})

test('the palette fits a phone', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  await admin.setViewportSize({ width: 390, height: 780 })
  await admin.getByRole('button', { name: 'Search', exact: true }).click()
  await palette(admin).fill('mail')
  const dialog = admin.getByRole('dialog')
  await expect(dialog.getByRole('option').first()).toBeVisible()
  const box = (await dialog.boundingBox())!
  expect(box.x).toBeGreaterThanOrEqual(0)
  expect(box.x + box.width).toBeLessThanOrEqual(390)
  expect(await admin.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390)
  await admin.context().close()
})

test('a saved report is found by name and opens that report, not the list', async ({ browser, request }) => {
  const carol = await as(request, 'carol@acme.test', 'carol-dev')
  const name = `Spend by supplier ${Date.now()}`
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  // The Reports page caches its list first; a report made afterwards must still open (no false "not found" from the stale list).
  const nav = admin.getByRole('navigation', { name: 'Main' })
  await nav.getByRole('link', { name: 'Reports', exact: true }).click()
  await expect(admin.getByRole('heading', { name: 'Reports', exact: true })).toBeVisible()
  await nav.getByRole('link', { name: 'Purchase orders' }).click()
  await carol('POST', '/saved-reports', { name, chart_type: 'table', shared: false, definition: { dataset: 'purchase_orders', dimensions: ['supplier'], measures: ['spend'] } })
  await search(admin, name)
  await expect(admin.getByRole('group', { name: /^Reports/ })).toBeVisible()
  await admin.screenshot({ path: 'test-results/search-saved-report-hit.png' })
  await admin.getByRole('group', { name: /^Reports/ }).getByRole('option', { name: new RegExp(name) }).click()
  await expect(admin).toHaveURL(/\/reports$/) // the open parameter is consumed once the report has loaded
  // The saved report itself is loaded: saving offers its own name, which only an opened report has.
  await admin.getByRole('button', { name: 'Save report' }).click()
  await expect(admin.getByLabel('Name')).toHaveValue(name)
  await expect(admin.getByText(/report was not found/)).toHaveCount(0)
  await admin.screenshot({ path: 'test-results/search-saved-report.png' })
  await admin.context().close()
})
