import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('stock received into one warehouse is transferred to another, and an oversized transfer is refused', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const code = `T${Date.now().toString().slice(-8)}`

  // A second warehouse in the same company.
  await alice.goto('/warehouses')
  await alice.getByRole('button', { name: 'Add warehouse' }).click()
  await alice.getByLabel('Code').fill(code)
  await alice.getByLabel('Name', { exact: true }).fill(`Transfer target ${code}`)
  await alice.getByRole('dialog').getByRole('button', { name: 'Add warehouse' }).click()
  await expect(alice.getByRole('cell', { name: code, exact: true })).toBeVisible()

  // Stock to move: alice orders, carol approves and receives it all.
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(`transfer ${code}`)
  await alice.getByLabel('Quantity 1').fill('5')
  await alice.getByLabel('Unit price 1').fill('1')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: /approved/i })).toBeVisible()
  await carol.getByLabel('Receive quantity 1').fill('5')
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByRole('heading', { name: /received/i })).toBeVisible()

  // Too much is refused whole.
  await alice.goto('/stock-transfers/new')
  await alice.getByRole('combobox', { name: 'To warehouse' }).click()
  await alice.getByRole('option', { name: new RegExp(code) }).click()
  await alice.getByLabel('Quantity 1').fill('99999999')
  await alice.getByRole('button', { name: 'Post transfer' }).click()
  await expect(alice.getByText(/not enough stock/i)).toBeVisible()

  // A fitting one posts at once and shows on its record page.
  await alice.getByLabel('Quantity 1').fill('2')
  await alice.getByRole('button', { name: 'Post transfer' }).click()
  await expect(alice.getByRole('heading', { name: /ST-\d+/ })).toBeVisible()
  await expect(alice.getByText(code).first()).toBeVisible()
})
