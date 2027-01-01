import { expect, test } from '@playwright/test'
import { pickCurrency } from './auth.js'

// Self-service organisations and per-organisation addresses (ADR 0022). Needs the API from scripts/e2e-isolated.sh
// (native sign-in, ATLAS_BASE_DOMAIN=localhost, ATLAS_SIGNUP=open). Chrome resolves *.localhost to loopback.

const PASSWORD = 'a-long-passphrase-for-tests'
/** `<slug>.localhost` on the same port as the web server under test. */
const at = (baseURL: string | undefined, slug: string, path: string) => `http://${slug}.localhost:${new URL(baseURL ?? 'http://localhost:5173').port}${path}`

test('sign up, run the wizard, sign out, then sign in on the organisation’s own address', async ({ page, browser, baseURL }) => {
  const slug = `acme${Date.now().toString(36)}`
  const email = `ada@${slug}.test`

  // The front page links to sign-up; the address is checked live; a reserved name is refused.
  await page.goto('/')
  await page.getByRole('button', { name: 'Create your organisation' }).click()
  await expect(page).toHaveURL(/\/signup$/)
  await page.getByLabel('Organisation name').fill(`Acme ${slug} Ltd`)
  await page.getByLabel('Address').fill('www')
  await expect(page.getByRole('status')).toContainText('reserved')
  await page.getByLabel('Address').fill(slug)
  await expect(page.getByRole('status')).toContainText('This address is free')
  await page.getByLabel('Your name').fill('Ada Admin')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()

  // The person lands in the setup wizard (no company exists yet) and finishes it.
  await expect(page).toHaveURL(/\/setup$/)
  const wizard = page.getByRole('form', { name: 'Set up your organisation' })
  await wizard.getByLabel('Organisation name').fill(`Acme ${slug} Ltd`)
  await wizard.getByLabel('Country (2 letters)').fill('GB')
  await pickCurrency(page, 'Currency', 'GBP', wizard)
  await wizard.getByRole('radio').first().check()
  await wizard.getByRole('button', { name: 'Set up my organisation' }).click()
  await expect(wizard).toHaveCount(0)

  // Administration > Organisation shows the address.
  await page.goto('/organisation')
  await expect(page.getByRole('heading', { name: 'Organisation', exact: true })).toBeVisible()
  await expect(page.getByText(`${slug}.localhost`).first()).toBeVisible()

  await page.getByRole('button', { name: /Account menu/ }).click()
  await page.getByRole('menuitem', { name: 'Sign out' }).click()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()

  // On its own address the sign-in page names the organisation, and the account works there.
  const own = await browser.newContext()
  const tab = await own.newPage()
  await tab.goto(at(baseURL, slug, '/sign-in'))
  await expect(tab.getByRole('heading', { name: `Sign in to Acme ${slug} Ltd` })).toBeVisible()
  await tab.getByLabel('Email').fill(email)
  await tab.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await tab.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(tab.getByRole('button', { name: /Account menu for Ada/ })).toBeVisible()
  await own.close()

  // Another organisation's address gives the generic failure for this account: alice belongs to the dev organisation.
  const other = await browser.newContext()
  const wrong = await other.newPage()
  await wrong.goto(at(baseURL, slug, '/sign-in'))
  await wrong.getByLabel('Email').fill('alice@acme.test')
  await wrong.getByLabel('Password', { exact: true }).fill('alice-dev')
  await wrong.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(wrong.locator('p[role="alert"]')).toContainText('email or password is not right')
  await other.close()
})

test('an unknown address shows the generic sign-in page', async ({ browser, baseURL }) => {
  const context = await browser.newContext()
  const page = await context.newPage()
  await page.goto(at(baseURL, 'nobody-lives-here', '/sign-in'))
  await expect(page.getByRole('heading', { name: 'Sign in', exact: true })).toBeVisible()
  await context.close()
})

test('an administrator deletes the organisation by typing its name, and nobody can sign in to it afterwards', async ({ page, browser }) => {
  const slug = `gone${Date.now().toString(36)}`
  const email = `dee@${slug}.test`
  const name = `Gone ${slug} Ltd`
  await page.goto('/signup')
  await page.getByLabel('Organisation name').fill(name)
  await page.getByLabel('Address').fill(slug)
  await page.getByLabel('Your name').fill('Dee Admin')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()
  await expect(page).toHaveURL(/\/setup$/)

  await page.goto('/organisation')
  const del = page.getByRole('button', { name: 'Delete organisation' })
  await expect(del).toBeDisabled()
  await page.getByLabel(`Type ${name} to confirm`).fill(name)
  await del.click()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()

  const again = await browser.newContext()
  const tab = await again.newPage()
  await tab.goto('/')
  await tab.getByRole('button', { name: 'Sign in' }).click()
  await tab.getByLabel('Email').fill(email)
  await tab.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await tab.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(tab.locator('p[role="alert"]')).toContainText('email or password is not right')
  await again.close()
})
