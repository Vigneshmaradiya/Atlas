import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('a BOM gets a version, an order is planned, and release is refused when components are short', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')

  await carol.goto('/boms')
  await carol.getByRole('button', { name: 'New BOM version' }).click()
  const dialog = carol.getByRole('dialog')
  // The first component option is the finished product itself, so pick the second product as the component.
  await dialog.getByRole('combobox', { name: 'Component 1' }).click()
  await carol.getByRole('option').nth(1).click()
  // More than any warehouse can hold, so release must be refused whatever the seed stock is.
  await dialog.getByLabel('Quantity per 1').fill('999999')
  await dialog.getByRole('button', { name: 'Save BOM' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(carol.getByRole('table', { name: 'Bills of materials' }).getByRole('row').nth(1)).toBeVisible()

  await carol.goto('/production-orders')
  await carol.getByRole('button', { name: 'New production order' }).click()
  const form = carol.getByRole('dialog')
  await form.getByLabel('Quantity').fill('1')
  await form.getByRole('button', { name: 'Create order' }).click()
  await expect(carol.getByRole('heading', { name: /^PRD-\d+/ })).toBeVisible()
  await expect(carol.getByText('Draft')).toBeVisible()

  await carol.getByRole('button', { name: 'Release' }).click()
  await expect(carol.getByRole('alert').filter({ hasText: /component .*only .* available/i })).toBeVisible()
  await expect(carol.getByRole('heading', { name: 'Component shortages' })).toBeVisible()

  await carol.getByRole('button', { name: 'Cancel order' }).click()
  await expect(carol.getByText('Cancelled')).toBeVisible()
  await carol.context().close()
})
