import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Shares one organisation with parallel specs: the field is optional, its label avoids Name, Code and Email, and it is switched off at the end.
test('a supplier record page shows details and custom fields, and an edit saves both', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()
  const label = `Grade ${stamp}`
  const nav = page.getByRole('navigation', { name: 'Main' })

  await nav.getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('button', { name: 'New field' }).click()
  await page.getByLabel('Label').fill(label)
  await page.getByRole('button', { name: 'Save field' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toBeVisible()

  await nav.getByRole('link', { name: 'Suppliers' }).click()
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill(`RP${stamp}`)
  await page.getByLabel('Name', { exact: true }).fill(`Record ${stamp}`)
  await page.getByRole('button', { name: 'Add supplier' }).last().click()
  await page.getByLabel('Search suppliers').fill(`RP${stamp}`)
  await page.getByRole('link', { name: `Record ${stamp}` }).click()

  // The record page opens with the name and the way back; the breadcrumb shows the name too.
  await expect(page.getByRole('heading', { level: 1, name: `Record ${stamp}` })).toBeVisible()
  await expect(page.getByRole('navigation', { name: 'Breadcrumb' })).toContainText(`Record ${stamp}`)
  const custom = page.getByRole('region', { name: 'Custom fields' })
  await expect(custom).toContainText(label)

  // A field added after the supplier existed can still be filled in.
  await page.getByRole('button', { name: 'Edit supplier' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel(label).fill('A+')
  await dialog.getByLabel('Phone').fill('555-0100')
  await dialog.getByRole('button', { name: 'Save supplier' }).click()
  await expect(custom).toContainText('A+')
  await expect(page.getByRole('region', { name: 'Details' })).toContainText('555-0100')

  await nav.getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('row', { name: new RegExp(label) }).getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Switch off' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toContainText('Inactive')
  await page.context().close()
})
