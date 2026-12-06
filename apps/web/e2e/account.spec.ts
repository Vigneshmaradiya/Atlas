import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Signing out must end the identity provider's session too, or "Sign in" silently logs the same person back in.
test('account menu shows who and where, and sign out lets a different user sign in', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.getByRole('button', { name: /Account menu/ }).click()
  await expect(page.getByText('alice@acme.test')).toBeVisible()
  await expect(page.getByRole('menu').getByText('Organisation')).toBeVisible()
  await page.getByRole('menuitem', { name: 'Sign out' }).click()

  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()
  await page.getByRole('button', { name: 'Sign in' }).click()
  // The login form appears (no silent re-login), so another person can sign in.
  await page.getByLabel('Username or email').fill('bob')
  await page.getByLabel('Password', { exact: true }).fill('bob-dev')
  await page.getByRole('button', { name: 'Sign In' }).click()
  await page.getByRole('button', { name: /Account menu/ }).click()
  await expect(page.getByText('bob@globex.test')).toBeVisible()
  await expect(page.getByRole('menu').getByText('Globex', { exact: true })).toBeVisible() // a different organisation, not Acme
  await page.context().close()
})
