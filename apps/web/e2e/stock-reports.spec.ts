import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('the stock overview lists warehouses and the ledger refuses a reversed date range', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const nav = page.getByRole('navigation', { name: 'Main' })

  await nav.getByRole('link', { name: 'Warehouse overview' }).click()
  await expect(page.getByRole('heading', { name: 'Stock overview' })).toBeVisible()
  await expect(page.getByRole('columnheader', { name: 'Available' })).toBeVisible()
  await expect(page.getByRole('columnheader', { name: 'Below reorder level' })).toBeVisible()

  await nav.getByRole('link', { name: 'Movement ledger' }).click()
  await expect(page.getByRole('heading', { name: 'Stock ledger' })).toBeVisible()
  await expect(page.getByRole('columnheader', { name: 'Balance' })).toBeVisible()

  // A reversed date range is refused in the page before any request.
  await page.getByLabel('From', { exact: true }).fill('2030-02-01')
  await page.getByLabel('To', { exact: true }).fill('2030-01-01')
  await expect(page.getByText(/From must not be after To/)).toBeVisible()
  await page.context().close()
})
