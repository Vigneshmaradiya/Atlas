import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an order page has an anchor bar that jumps to a section and shows where you are', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/purchase-orders/new')
  await page.getByLabel('Notes').fill(`anchor ${Date.now()}`)
  await page.getByLabel('Quantity 1').fill('1')
  await page.getByLabel('Unit price 1').fill('10')
  await page.getByRole('button', { name: 'Create draft' }).click()
  await expect(page.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()

  const bar = page.getByRole('navigation', { name: 'Sections' })
  // A draft has no receiving yet, so the bar offers only what the page shows.
  await expect(bar.getByRole('link')).toHaveText(['Overview', 'Items', 'Approvals'])
  await expect(bar.getByRole('link', { name: 'Overview' })).toHaveAttribute('aria-current', 'location')

  await bar.getByRole('link', { name: 'Items' }).click()
  await expect(bar.getByRole('link', { name: 'Items' })).toHaveAttribute('aria-current', 'location')
  await expect(page.getByRole('heading', { name: 'Items', level: 2 })).toBeInViewport()

  // Once the header has scrolled away, the bar carries the order number so you still know where you are.
  const number = (await page.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]
  await expect(bar).toContainText(number)
  await page.context().close()
})
