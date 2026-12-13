import { expect, test } from '@playwright/test'
import { loginAs, submitSignIn } from './auth.js'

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
  await submitSignIn(page, 'bob', 'bob-dev')
  await page.getByRole('button', { name: /Account menu/ }).click()
  await expect(page.getByText('bob@globex.test')).toBeVisible()
  await expect(page.getByRole('menu').getByText('Globex', { exact: true })).toBeVisible() // a different organisation, not Acme
  await page.context().close()
})

test('the profile page edits the display name and language, and lists sessions with sign out everywhere', async ({ browser }) => {
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await page.getByRole('button', { name: /Account menu/ }).click()
  await page.getByRole('menuitem', { name: 'Profile' }).click()
  await expect(page.getByRole('heading', { name: 'Your profile' })).toBeVisible()
  const name = page.getByLabel('Display name')
  await expect(name).not.toHaveValue('')
  const original = await name.inputValue()
  await name.fill('Bob Renamed')
  await expect(page.getByRole('combobox', { name: 'Language' })).toContainText('English')
  await page.getByRole('button', { name: 'Save profile' }).click()
  await expect(page.getByText('Profile saved')).toBeVisible()
  await page.reload()
  await expect(page.getByLabel('Display name')).toHaveValue('Bob Renamed')
  await expect(page.getByText('This device')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Sign out everywhere' })).toBeVisible()
  await page.getByLabel('Display name').fill(original)
  await page.getByRole('button', { name: 'Save profile' }).click()
  await expect(page.getByText('Profile saved')).toBeVisible()
  await page.context().close()
})
