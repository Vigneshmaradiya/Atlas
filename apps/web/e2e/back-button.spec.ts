import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('the Back button returns to the page you came from, or one level up on a direct visit', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await alice.goto('/suppliers')
  await alice.getByRole('link', { name: 'Purchase orders' }).first().click()
  await expect(alice).toHaveURL(/\/purchase-orders/)
  await alice.getByRole('button', { name: 'Go back' }).click()
  await expect(alice).toHaveURL(/\/suppliers/)
  await alice.goto('/purchase-orders/new') // opened directly: no history to go back to, so Back goes up one level
  await alice.getByRole('button', { name: 'Go back' }).click()
  await expect(alice).toHaveURL(/\/purchase-orders$/)
})
