import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('run an example report, save it, pin it to Home and open it again', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const nav = page.getByRole('navigation', { name: 'Main' })

  await nav.getByRole('link', { name: 'Reports', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Reports', exact: true })).toBeVisible()

  // An example fills the builder and runs it; the grid shows the chosen columns.
  await page.getByRole('button', { name: 'Production orders by status' }).click()
  // A fresh database may have no production orders; then the grid says so instead of showing headers.
  const noRows = page.getByText('No rows')
  await expect(page.getByRole('columnheader', { name: 'Status' }).or(noRows)).toBeVisible()
  await expect(page.getByRole('checkbox', { name: 'Status', exact: true })).toBeChecked()

  // Changing the report and running again works; a second dimension adds a column.
  await page.getByRole('checkbox', { name: 'Product', exact: true }).check()
  await page.getByRole('button', { name: 'Run report' }).click()
  await expect(page.getByRole('columnheader', { name: 'Product' }).or(noRows)).toBeVisible()

  // Save, then pin to Home.
  const name = `E2E report ${Date.now()}`
  await page.getByRole('button', { name: 'Save report' }).click()
  await page.getByLabel('Name').fill(name)
  await page.getByRole('dialog').getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByRole('button', { name }).first()).toBeVisible()
  await page.getByRole('button', { name: `Pin ${name} to Home` }).click()

  await nav.getByRole('link', { name: 'Home' }).click()
  await expect(page.getByRole('region', { name })).toBeVisible()

  // Clean up so reruns start clean.
  await nav.getByRole('link', { name: 'Reports', exact: true }).click()
  await page.getByRole('button', { name: `Delete ${name}` }).click()
  await expect(page.getByRole('button', { name })).toHaveCount(0)
  await page.context().close()
})
