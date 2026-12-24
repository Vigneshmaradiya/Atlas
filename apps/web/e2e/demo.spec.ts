import { expect, request as pwRequest, test } from '@playwright/test'
import { execFileSync } from 'node:child_process'
import path from 'node:path'
import { loginAs } from './auth.js'

// Demo mode (ADR 0042). scripts/e2e-isolated.sh starts the API with ATLAS_DEMO=1 (7 days) and open sign-up. The shared demo organisation
// is made here the way scripts/demo-reset.sh makes it, minus the long seed: sign up, set up a company, add one customer, then
// `atlas-api demo adopt` gives it the shared address. Serial: the visitors share it.
test.describe.configure({ mode: 'serial' })

const SHARED = 'atlas-demo'
const CODE = `DEMO${Date.now().toString().slice(-6)}`
const PASSWORD = 'a-long-passphrase-for-tests'
const base = () => process.env.E2E_BASE_URL ?? 'http://localhost:5173'

test.beforeAll(async () => {
  const api = await pwRequest.newContext({ baseURL: base() })
  const slug = `demo-seed-${Date.now().toString(36)}`
  const up = await api.post('/api/signup', { data: { organisation: 'Larkspur Demo', slug, admin_name: 'Seed Admin', email: `seed@${slug}.test`, password: PASSWORD } })
  expect(up.ok(), await up.text()).toBe(true)
  const headers = { Authorization: `Bearer ${((await up.json()) as { access_token: string }).access_token}` }
  const setup = await api.post('/api/setup/apply', { headers, data: { organisation_name: 'Larkspur Demo', country: 'IN', currency: 'INR', fiscal_year_start_month: 4, industry_pack: 'manufacturing' } })
  expect(setup.ok(), await setup.text()).toBe(true)
  const customer = await api.post('/api/customers', { headers, data: { code: CODE, name: 'Larkspur Test Customer' } })
  expect(customer.ok(), await customer.text()).toBe(true)
  await api.dispose()
  // The same command family the reset script runs against the database (the e2e database, not the dev one).
  execFileSync(path.resolve(process.cwd(), '../../target/debug/atlas-api'), ['demo', 'adopt', slug], {
    env: { ...process.env, ATLAS_DEMO_ORG_SLUG: SHARED, DATABASE_URL: process.env.E2E_DATABASE_URL ?? process.env.DATABASE_URL },
    stdio: 'pipe',
  })
})

test('Try with demo data lands in the shared organisation with its data, a banner, and no way to administer', async ({ page }, info) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Try with demo data' })).toBeVisible()
  await expect(page.getByText('reset every night, and that account lasts 7 days')).toBeVisible()
  if (process.env.E2E_SHOTS) await page.screenshot({ path: path.join(process.env.E2E_SHOTS, 'demo-sign-in.png') })

  await page.getByRole('button', { name: 'Try with demo data' }).click()
  const banner = page.getByRole('status').filter({ hasText: 'Demo:' })
  await expect(banner).toContainText('you share this organisation with other visitors, and it is reset every night. Do not enter real data.')
  await expect(page.getByRole('button', { name: /Account menu for Visitor/ })).toBeVisible()

  // The seeded data is there ...
  await page.goto('/customers')
  await expect(page.getByRole('cell', { name: CODE, exact: true })).toBeVisible()
  if (process.env.E2E_SHOTS) await page.screenshot({ path: path.join(process.env.E2E_SHOTS, 'demo-app-banner.png') })
  // ... the visitor can create documents ...
  await page.getByRole('button', { name: 'Add customer' }).click()
  await page.getByLabel('Code').fill(`V${Date.now().toString().slice(-8)}`)
  await page.getByLabel('Name', { exact: true }).fill(`Visitor customer ${info.workerIndex}`)
  await page.getByRole('dialog').getByRole('button', { name: 'Add customer' }).click()
  await expect(page.getByRole('cell', { name: /Visitor customer/ })).toBeVisible()
  // ... but not administer people.
  const users = page.waitForResponse((r) => /\/api\/users(\?|$)/.test(r.url()))
  await page.goto('/users')
  expect((await users).status()).toBe(403)
})

test('the banner says what is true of each organisation, and a visitor address is not an ordinary sign-in', async ({ browser, page }) => {
  // The operator's own organisation (the dev one) is permanent: no banner, so nothing claims its data will go.
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await expect(alice.getByRole('status').filter({ hasText: 'Demo:' })).toHaveCount(0)
  await alice.context().close()
  // An organisation made through sign-up on a demo server expires, and says when.
  const slug = `demo-exp-${Date.now().toString(36)}`
  const api = await pwRequest.newContext({ baseURL: base() })
  const up = await api.post('/api/signup', { data: { organisation: 'Expiring Ltd', slug, admin_name: 'Ada Admin', email: `ada@${slug}.test`, password: PASSWORD } })
  expect(up.ok(), await up.text()).toBe(true)
  await api.dispose()
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await page.getByLabel('Email').fill(`ada@${slug}.test`)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(page.getByRole('status').filter({ hasText: 'Demo:' })).toContainText(/this organisation and its data are deleted on .*\d{4}\. Do not enter real data\./)
  // A visitor's address has no password: signing in with it fails like any wrong password.
  const other = await browser.newPage()
  await other.goto('/')
  await other.getByRole('button', { name: 'Sign in' }).click()
  await other.getByLabel('Email').fill('visitor-000000@demo.invalid')
  await other.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await other.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(other.locator('#signin-error')).toContainText('The email or password is not right')
})
