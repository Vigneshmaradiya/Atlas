import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Specs share one organisation and run in parallel, so the field is optional, its label avoids Name, Code and Email,
// and it is switched off again at the end.
test('an administrator adds a custom field that shows in the supplier form, is validated, and appears as a column', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()
  const label = `Rating ${stamp}`
  const nav = page.getByRole('navigation', { name: 'Main' })

  await nav.getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('button', { name: 'New field' }).click()
  await page.getByLabel('Label').fill(label)
  await expect(page.getByLabel('Key')).toHaveValue(`rating_${stamp}`)
  await page.getByRole('combobox', { name: 'Type' }).click()
  await page.getByRole('option', { name: 'Number' }).click()
  await page.getByRole('button', { name: 'Save field' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toBeVisible()

  await nav.getByRole('link', { name: 'Suppliers' }).click()
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Code').fill(`CF${stamp}`)
  await page.getByLabel('Name', { exact: true }).fill(`Custom ${stamp}`)
  const rating = page.getByLabel(label)
  await rating.fill('4.555')
  await page.getByRole('button', { name: 'Add supplier' }).last().click()
  await expect(page.locator(`#cf-rating_${stamp}-error`)).toBeVisible() // too many decimal places, explained under the field
  await rating.fill('4.5')
  await page.getByRole('button', { name: 'Add supplier' }).last().click()

  await page.getByLabel('Search suppliers').fill(`CF${stamp}`)
  await page.getByRole('button', { name: 'Columns' }).click()
  await page.getByRole('menuitemcheckbox', { name: label }).click()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('row', { name: new RegExp(`CF${stamp}`) })).toContainText('4.5')

  // Leave the shared organisation as it was.
  await nav.getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('row', { name: new RegExp(label) }).getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Switch off' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toContainText('Inactive')
  await page.context().close()
})

test('a field added for purchase orders shows in the order form and on the order page', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()
  const label = `Cost centre ${stamp}`
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('tab', { name: 'Purchase orders' }).click()
  await page.getByRole('button', { name: 'New field' }).click()
  await page.getByLabel('Label').fill(label)
  await page.getByRole('button', { name: 'Save field' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toBeVisible()

  await page.goto('/purchase-orders/new')
  await page.getByLabel('Quantity 1').fill('1')
  await page.getByLabel('Unit price 1').fill('10')
  await page.getByLabel(label).fill('CC-42')
  await page.getByRole('button', { name: 'Create draft' }).click()
  await expect(page.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await expect(page.getByRole('region', { name: 'Custom fields' })).toContainText('CC-42')

  // An edit keeps the value and can change it.
  await page.getByRole('link', { name: 'Edit' }).click()
  await expect(page.getByLabel(label)).toHaveValue('CC-42')
  await page.getByLabel(label).fill('CC-43')
  await page.getByRole('button', { name: 'Save draft' }).click()
  await expect(page.getByRole('region', { name: 'Custom fields' })).toContainText('CC-43')

  // Leave the shared organisation as it was (the value stays on the order; the field is only switched off).
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('tab', { name: 'Purchase orders' }).click()
  await page.getByRole('row', { name: new RegExp(label) }).getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Switch off' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toContainText('Inactive')
  await page.context().close()
})

test('a field added for order lines shows on each line and is kept on edit', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const label = `Line note ${Date.now()}`
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('tab', { name: 'Order lines' }).click()
  await page.getByRole('button', { name: 'New field' }).click()
  await page.getByLabel('Label').fill(label)
  await page.getByRole('button', { name: 'Save field' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toBeVisible()

  await page.goto('/purchase-orders/new')
  await page.getByLabel('Quantity 1').fill('1')
  await page.getByLabel('Unit price 1').fill('10')
  await page.getByLabel(label).fill('dock 4')
  await page.getByRole('button', { name: 'Create draft' }).click()
  await expect(page.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()

  await page.getByRole('link', { name: 'Edit' }).click()
  await expect(page.getByLabel(label)).toHaveValue('dock 4')

  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Custom fields' }).click()
  await page.getByRole('tab', { name: 'Order lines' }).click()
  await page.getByRole('row', { name: new RegExp(label) }).getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Switch off' }).click()
  await expect(page.getByRole('row', { name: new RegExp(label) })).toContainText('Inactive')
  await page.context().close()
})
