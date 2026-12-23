import { expect, test, type Page } from '@playwright/test'

// The public front page and /signup when sign-up is closed, invite-only or its settings cannot be loaded.
// The config answer is mocked, so these run whatever mode the test API was started in.
const config = (page: Page, body: object | number) => page.route('**/signup/config', (r) =>
  typeof body === 'number' ? r.fulfill({ status: body, json: { error: 'down' } }) : r.fulfill({ json: body }))

test('closed: the front page offers no sign-up button and /signup gives three next steps', async ({ page }) => {
  await config(page, { open: false, invite_code_required: false })
  await page.goto('/')
  await expect(page.getByRole('link', { name: 'Run it yourself' }).first()).toBeVisible()
  await expect(page.getByRole('button', { name: 'Sign in' }).first()).toBeVisible()
  for (const name of ['Create your organisation', 'Get started free']) await expect(page.getByRole('button', { name })).toHaveCount(0)

  await page.goto('/signup')
  await expect(page.getByRole('heading', { name: 'Sign-up is closed' })).toBeVisible()
  await expect(page.getByText('created by its administrator')).toBeVisible()
  await expect(page.getByText('./scripts/install.sh --admin "Your Org" you@example.com')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Open the install guide' })).toHaveAttribute('href', /docs\/operations\/install\.md$/)
  await expect(page.getByRole('link', { name: 'Sign in' })).toBeVisible()
  await expect(page.getByText(/@acme\.test|-dev\b/)).toHaveCount(0)
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => undefined)
  await page.getByRole('button', { name: 'Copy install command' }).click()
  await expect(page.getByRole('button', { name: 'Copied install command' })).toBeVisible()
})

test('open: the front page keeps its sign-up buttons', async ({ page }) => {
  await config(page, { open: true, invite_code_required: false })
  await page.goto('/')
  await expect(page.getByRole('button', { name: 'Create your organisation' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Get started free' }).first()).toBeVisible()
})

test('the public pages: nav reaches Product, Roadmap and Docs, labels are honest, old anchors redirect', async ({ page }) => {
  await config(page, { open: false, invite_code_required: false })
  await page.goto('/')
  const nav = page.getByRole('navigation', { name: 'Site' })
  await nav.getByRole('link', { name: 'Product' }).click()
  await expect(page).toHaveURL(/\/product$/)
  await expect(page.getByRole('heading', { level: 1, name: 'What works today.' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Finance' }).locator('..').getByText('Foundation')).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Procure' }).locator('..').getByText('Working')).toBeVisible()
  await expect(page.getByText('Planned', { exact: true }).first()).toBeVisible()
  // The stale claims are gone: invoicing and receipts are built.
  await expect(page.getByText('No invoicing yet')).toHaveCount(0)
  await expect(page.getByText('Customer invoice', { exact: true }).first()).toBeVisible()

  await nav.getByRole('link', { name: 'Roadmap' }).click()
  await expect(page).toHaveURL(/\/roadmap$/)
  await expect(page.getByRole('heading', { name: 'Banking' })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Maintenance' })).toBeVisible()

  await nav.getByRole('link', { name: 'Docs' }).click()
  await expect(page).toHaveURL(/\/docs$/)
  await expect(page.getByRole('link', { name: 'Getting started' })).toHaveAttribute('href', /docs\/user-guide\/getting-started\.md$/)
  await expect(page.getByRole('link', { name: 'the guide index' })).toHaveAttribute('href', /docs\/user-guide\/README\.md$/)

  await page.goto('/#roadmap')
  await expect(page).toHaveURL(/\/roadmap$/)
})

test('the home page is short and has no status chips, and no page scrolls sideways at 360px', async ({ page }) => {
  await config(page, { open: false, invite_code_required: false })
  await page.setViewportSize({ width: 360, height: 800 })
  for (const path of ['/', '/product', '/roadmap', '/docs']) {
    await page.goto(path)
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), path).toBe(true)
  }
  await page.goto('/')
  await expect(page.getByText('Foundation', { exact: true })).toHaveCount(0)
  await expect(page.getByText('Planned', { exact: true })).toHaveCount(0)
})

test('invite-only explains itself, and a failed config can be retried', async ({ page }) => {
  await config(page, { open: true, invite_code_required: true })
  await page.goto('/signup')
  await expect(page.getByText('invitation-only')).toBeVisible()
  await expect(page.getByLabel('Invitation code')).toBeVisible()

  await page.unroute('**/signup/config')
  await config(page, 500)
  await page.goto('/signup')
  await expect(page.getByText('could not load the sign-up settings')).toBeVisible()
  await expect(page.getByText('another identity service')).toHaveCount(0)
  await page.unroute('**/signup/config')
  await config(page, { open: false, invite_code_required: false })
  await page.getByRole('button', { name: 'Try again' }).click()
  await expect(page.getByRole('heading', { name: 'Sign-up is closed' })).toBeVisible()
})
