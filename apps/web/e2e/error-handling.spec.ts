import { expect, test, type Page, type Route } from '@playwright/test'
import { loginAs, submitSignIn } from './auth.js'

// What a person sees when something goes wrong (PR B): one banner when the API is down, plain messages for 403 and 429, a reference
// to quote for a server error, field errors, one submit per click, and back to the page after a session ends.

const nav = (page: Page) => page.getByRole('navigation', { name: 'Main' })
const toSuppliers = async (page: Page) => { await nav(page).getByRole('link', { name: 'Suppliers' }).click(); await expect(page.getByRole('heading', { name: 'Suppliers' })).toBeVisible() }
const openAdd = async (page: Page) => {
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill('ERR-1')
  await page.getByLabel('Name', { exact: true }).fill('Error Case Ltd')
}
const submit = (page: Page) => page.getByRole('dialog').getByRole('button', { name: 'Add supplier' })
/** Answers the supplier create call with `status` and leaves every other call alone. */
const stubCreate = (page: Page, status: number, body: unknown, headers: Record<string, string> = {}, onCall?: () => void) =>
  page.route('**/api/suppliers', async (route: Route) => {
    if (route.request().method() !== 'POST') return route.fallback()
    onCall?.()
    await route.fulfill({ status, headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) })
  })

test('with the API unreachable there is one banner, not a pile of toasts, and Retry brings the data back', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  let probes = 0
  await page.route('**/api/**', (route) => { if (route.request().url().includes('/api/livez')) probes += 1; return route.abort('connectionrefused') })
  await nav(page).getByRole('link', { name: 'Suppliers' }).click()
  await nav(page).getByRole('link', { name: 'Customers' }).click()
  const banner = page.getByRole('alert').filter({ hasText: 'Atlas cannot be reached' })
  await expect(banner).toHaveCount(1)
  await expect(page.locator('[data-sonner-toast]')).toHaveCount(0)
  await page.screenshot({ path: 'test-results/b-unreachable-banner.png' })
  // Retry while the API is still down: it asks the API (one probe) and the banner stays.
  const retry = banner.getByRole('button', { name: 'Retry' })
  await retry.click()
  await expect.poll(() => probes).toBeGreaterThan(0)
  await expect(retry).toBeEnabled()
  await expect(banner).toHaveCount(1)
  // The API is back: Retry clears the banner.
  await page.unroute('**/api/**')
  await retry.click()
  await expect(banner).toHaveCount(0)
  await expect(page.getByRole('heading', { name: 'Customers' })).toBeVisible()
  await page.context().close()
})

test('a page that does not exist says so and leads back Home', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/no-such-page')
  await expect(page.getByText('This page does not exist.')).toBeVisible()
  await page.getByRole('link', { name: 'Back to Home' }).click()
  await expect(page).toHaveURL(/\/$/)
  await page.context().close()
})

test('a refusal for a missing permission names the permission in plain words', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await stubCreate(page, 403, { error: { code: 'forbidden', message: 'not permitted', permission: 'supplier.write', request_id: 'req-403' } })
  await openAdd(page)
  await submit(page).click()
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText(`You don't have permission to do this (it needs "supplier.write"). Ask an administrator to add it to your role.`)
  await page.context().close()
})

test('too many requests says how long to wait', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await stubCreate(page, 429, { error: { code: 'rate_limited', message: 'rate limit exceeded, try again later' } }, { 'retry-after': '7' })
  await openAdd(page)
  await submit(page).click()
  const alert = page.getByRole('dialog').getByRole('alert')
  await expect(alert).toContainText('Try again in 7 seconds.')
  await page.screenshot({ path: 'test-results/b-429.png' })
  await page.context().close()
})

test('a refusal with no named permission keeps what the server said', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await stubCreate(page, 403, { error: { code: 'forbidden', message: 'your account is deactivated' } })
  await openAdd(page)
  await submit(page).click()
  const alert = page.getByRole('dialog').getByRole('alert')
  await expect(alert).toContainText('your account is deactivated')
  await expect(alert).not.toContainText("You don't have permission")
  await page.context().close()
})

test('an answer that never starts is given up on after 30 seconds, with a plain message', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await page.clock.install() // the page's timers can now be moved forward: no real 30 second wait
  await page.route('**/api/suppliers', (route) => { if (route.request().method() !== 'POST') return route.fallback() }) // never answers
  await openAdd(page)
  await submit(page).click()
  await page.clock.fastForward(31_000)
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('Atlas took too long to answer. Try again.')
  await page.context().close()
})

test('a request the page itself cancels is not reported as a timeout or an outage', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.clock.install()
  await page.route('**/api/customers**', () => {}) // never answers; leaving the page cancels it
  await nav(page).getByRole('link', { name: 'Customers' }).click()
  await nav(page).getByRole('link', { name: 'Suppliers' }).click()
  await expect(page.getByRole('heading', { name: 'Suppliers' })).toBeVisible()
  await page.clock.fastForward(31_000)
  await expect(page.getByText('took too long')).toHaveCount(0)
  await expect(page.getByRole('alert').filter({ hasText: 'Atlas cannot be reached' })).toHaveCount(0)
  await page.context().close()
})

test('a server error shows a reference to quote, copyable, and nothing from inside', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'])
  await toSuppliers(page)
  await stubCreate(page, 500, { error: { code: 'internal', message: 'internal server error', request_id: 'req-forced-500' } }, { 'x-request-id': 'req-forced-500' })
  await openAdd(page)
  await submit(page).click()
  const alert = page.getByRole('dialog').getByRole('alert')
  await expect(alert).toContainText('Something went wrong on our side. Try again.')
  await expect(alert).toContainText('Reference: req-forced-500')
  await page.screenshot({ path: 'test-results/b-500-reference.png' })
  await alert.getByRole('button', { name: 'Copy reference' }).click()
  await expect(alert.getByRole('button', { name: 'Copied reference' })).toBeVisible()
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('req-forced-500')
  await page.context().close()
})

test('an error from the real API carries its request id in the body as well as the header', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  const res = await page.request.get('/api/no-such-route')
  expect(res.status()).toBe(404)
  const body = await res.json()
  expect(body.error.request_id).toBe(res.headers()['x-request-id'])
  await page.context().close()
})

test('a 422 that names its field marks that field; the sign-up form does too', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill('bad code!') // passes the browser's checks; the API refuses it and names `code`
  await page.getByLabel('Name', { exact: true }).fill('Field Case Ltd')
  await submit(page).click()
  await expect(page.getByLabel('Code')).toHaveAttribute('aria-invalid', 'true')
  await expect(page.locator('#s-code-error')).toContainText('must be 1-20 characters')
  await expect(page.getByLabel('Code')).toBeFocused()
  await page.screenshot({ path: 'test-results/b-field-error.png' })
  await page.context().close()

  const ctx = await browser.newContext()
  const signup = await ctx.newPage()
  await signup.goto('/signup')
  const email = `fields.${Date.now()}@example.test`
  await signup.getByLabel('Organisation name').fill(`Fields ${Date.now().toString(36)} Ltd`)
  await signup.getByLabel('Your name').fill('Fran Fields')
  await signup.getByLabel('Email').fill(email)
  await signup.getByLabel('Password', { exact: true }).fill(email) // the policy refuses a password that is the email address
  await signup.getByRole('button', { name: 'Create organisation' }).click()
  await expect(signup.getByLabel('Password', { exact: true })).toHaveAttribute('aria-invalid', 'true')
  await expect(signup.locator('#signup-error')).toContainText('email address')
  await ctx.close()
})

test('a double click sends the form once', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  let calls = 0
  await page.route('**/api/suppliers', async (route) => { // a slow answer, so the second click lands while the first is still under way
    if (route.request().method() !== 'POST') return route.fallback()
    calls += 1
    await new Promise((r) => setTimeout(r, 700))
    await route.fulfill({ status: 500, json: { error: { code: 'internal', message: 'internal server error' } } })
  })
  await openAdd(page)
  await submit(page).dblclick()
  await expect(page.getByRole('dialog').getByRole('alert')).toBeVisible()
  await page.waitForTimeout(500)
  expect(calls).toBe(1)
  await page.context().close()
})

test('when the session ends the person signs in again and lands on the page they were on', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await toSuppliers(page)
  await page.route('**/api/auth/refresh', (route) => route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'session ended' } } }))
  await page.route('**/api/customers**', (route) => route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'authentication required' } } }))
  await nav(page).getByRole('link', { name: 'Customers' }).click()
  await expect(page).toHaveURL(/\/sign-in$/)
  await expect(page.getByText('Your session has ended')).toBeVisible()
  await page.unroute('**/api/auth/refresh')
  await submitSignIn(page, 'alice', 'alice-dev')
  await expect(page).toHaveURL(/customers/) // back on the page they were on, not Home
  await expect(page.getByRole('heading', { name: 'Customers' })).toBeVisible()
  await page.context().close()
})

test('a page script that cannot be fetched after a deploy offers a reload', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.route(/\/_next\/static\/chunks\/.*\.js/, (route) => route.abort())
  await nav(page).getByRole('link', { name: 'Warehouses' }).click()
  await expect(page.getByText('Atlas has been updated')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Reload' })).toBeVisible()
  // Leaving the crashed page opens the next one (the crash screen does not follow the person around).
  await page.unroute(/\/_next\/static\/chunks\/.*\.js/)
  await nav(page).getByRole('link', { name: 'Suppliers' }).click()
  await expect(page.getByRole('heading', { name: 'Suppliers' })).toBeVisible()
  await expect(page.getByText('Atlas has been updated')).toHaveCount(0)
  await page.context().close()
})
