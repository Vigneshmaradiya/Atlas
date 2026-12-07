import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator adds a supplier in the dialog, finds it by search and deactivates it', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Suppliers' }).click()
  const code = `E2E${Date.now()}`.slice(0, 20)
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill(code)
  await page.getByLabel('Name').fill(`Supplier ${code}`)
  await page.getByRole('dialog').getByRole('button', { name: 'Add supplier' }).click()
  await expect(page.getByRole('dialog')).toBeHidden()
  await page.getByLabel('Search suppliers').fill(code)
  const row = page.getByRole('row', { name: new RegExp(code) })
  await expect(row).toContainText('Active')

  // The same code cannot be used twice: the server says so inside the dialog.
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill(code)
  await page.getByLabel('Name').fill('Duplicate')
  await page.getByRole('dialog').getByRole('button', { name: 'Add supplier' }).click()
  await expect(page.getByRole('dialog').getByRole('alert')).toBeVisible()
  await page.getByRole('button', { name: 'Cancel' }).click()
  await page.getByRole('button', { name: 'Discard' }).click() // typed text: the dialog asks before throwing it away
  await expect(page.getByRole('dialog')).toBeHidden()

  await row.getByRole('button', { name: 'Deactivate' }).click()
  await expect(row).toContainText('Inactive')
  await page.context().close()
})
