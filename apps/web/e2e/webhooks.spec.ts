import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator adds a webhook endpoint, sees its secret once, and switches it off', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const url = `https://example.com/hooks/${Date.now()}`
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Webhooks' }).click()
  await page.getByRole('button', { name: 'Add endpoint' }).click()
  // Needs an address and at least one event before it can be saved.
  await expect(page.getByRole('button', { name: 'Save endpoint' })).toBeDisabled()
  await page.getByLabel('Address').fill('http://example.com/plain')
  await page.getByRole('checkbox', { name: 'purchase_order.approved' }).check()
  await page.getByRole('button', { name: 'Save endpoint' }).click()
  await expect(page.getByRole('dialog').getByText('url must start with https://')).toBeVisible()
  await page.getByLabel('Address').fill(url)
  await page.getByRole('button', { name: 'Save endpoint' }).click()

  const secret = page.locator('code[aria-label="Signing secret"]')
  await expect(secret).toHaveText(/^whsec_[0-9a-f]{64}$/)
  await page.getByRole('button', { name: 'Done' }).click()
  const row = page.getByRole('row', { name: new RegExp(url.replace(/[/.]/g, '\\$&')) })
  await expect(row).toContainText('1 of 3')
  await expect(page.getByText('whsec_')).toHaveCount(0) // never shown again

  await row.getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Delivery log' }).click()
  await expect(page.getByText('Nothing sent yet')).toBeVisible()
  await page.keyboard.press('Escape')

  await row.getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Replace secret' }).click()
  await expect(page.locator('code[aria-label="Signing secret"]')).toHaveText(/^whsec_/)
  await page.getByRole('button', { name: 'Done' }).click()

  // Leave the shared organisation as it was.
  await row.getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Switch off' }).click()
  await expect(row).toContainText('Inactive')
  await page.context().close()
})

test('a record that does not exist says so, with a way back, instead of offering to retry', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/purchase-orders/00000000-0000-4000-8000-000000000000')
  await expect(page.getByText('This record does not exist')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Try again' })).toHaveCount(0)
  await page.getByRole('link', { name: 'Back to the list' }).click()
  await expect(page).toHaveURL(/\/purchase-orders$/)
  await page.context().close()
})
