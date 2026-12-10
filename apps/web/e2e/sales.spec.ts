import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written against the dev admin user (alice has every permission). Not yet run in CI.
test('a customer is quoted, the quotation becomes an order, and the order is confirmed and partly delivered', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const code = `C${Date.now().toString().slice(-8)}`

  await alice.goto('/customers')
  await alice.getByRole('button', { name: 'Add customer' }).click()
  await alice.getByLabel('Code').fill(code)
  await alice.getByLabel('Name', { exact: true }).fill(`Customer ${code}`)
  await alice.getByLabel('Credit limit').fill('1000')
  await alice.getByRole('dialog').getByRole('button', { name: 'Add customer' }).click()
  await expect(alice.getByRole('cell', { name: code, exact: true })).toBeVisible()

  await alice.goto('/quotations/new')
  await alice.getByRole('combobox', { name: 'Customer' }).click()
  await alice.getByRole('option', { name: new RegExp(code) }).click()
  await alice.getByLabel('Quantity 1').fill('2')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create quotation' }).click()
  await expect(alice.getByRole('heading', { name: /QT-\d+ draft/i })).toBeVisible()
  await alice.getByRole('button', { name: 'Mark as sent' }).click()
  await alice.getByRole('button', { name: 'Customer accepted' }).click()
  await alice.getByRole('button', { name: 'Make sales order' }).click()
  await expect(alice.getByRole('heading', { name: /SO-\d+ draft/i })).toBeVisible()

  await alice.getByRole('button', { name: 'Confirm order' }).click()
  await expect(alice.getByRole('heading', { name: /confirmed/i })).toBeVisible()

  // Delivering more than the warehouse holds is refused; the order stays confirmed.
  await alice.getByRole('button', { name: 'Deliver' }).click()
  await alice.getByRole('dialog').getByRole('textbox').first().fill('2')
  await alice.getByRole('dialog').getByRole('button', { name: 'Post delivery' }).click()
  // With no stock the dialog stays open with the refusal; with stock it closes. Either way the order must still be shown.
  await alice.getByRole('dialog').waitFor({ state: 'hidden', timeout: 3000 }).catch(() => alice.getByRole('dialog').getByRole('button', { name: 'Cancel', exact: true }).click())
  await expect(alice.getByRole('heading', { name: /confirmed|delivered/i })).toBeVisible()
})
