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
