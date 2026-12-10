import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written for the admin (carol) and a plain user (bob) of the dev organisation. Not run in CI (there is none) nor yet locally.
test('AI is off by default: no Ask Atlas button, and the settings page explains what leaves the system', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await expect(page.getByRole('button', { name: 'Ask Atlas' })).toHaveCount(0)
  await page.goto('/ai')
  await expect(page.getByRole('heading', { name: 'AI assistant' })).toBeVisible()
  await expect(page.getByRole('switch', { name: /Turn on AI/ })).not.toBeChecked()
  await expect(page.getByText(/sent to the provider you choose/)).toBeVisible()
  // The server refuses to switch AI on without an endpoint and model.
  await page.getByRole('switch', { name: /Turn on AI/ }).check()
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText(/endpoint and model are required/i)).toBeVisible()
  await page.context().close()
})

test('someone without ai.settings has no AI settings page and no assistant', async ({ browser }) => {
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'AI assistant' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Ask Atlas' })).toHaveCount(0)
  await page.context().close()
})
