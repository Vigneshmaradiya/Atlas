import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('stock is reserved, an oversized reservation is refused, and issuing takes the stock out', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const ref = `job ${Date.now()}`

  // Stock to reserve: one received order.
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(ref)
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

  await alice.goto('/stock-reservations')
  await alice.getByRole('button', { name: 'New reservation' }).click()
  const dialog = alice.getByRole('dialog')
  await dialog.getByLabel('Quantity').fill('99999999')
  await dialog.getByLabel('What it is for').fill(ref)
  await dialog.getByRole('button', { name: 'Reserve' }).click()
  await expect(dialog.getByText(/only .* is available/i)).toBeVisible()

  await dialog.getByLabel('Quantity').fill('2')
  await dialog.getByRole('button', { name: 'Reserve' }).click()
  await expect(dialog).toHaveCount(0)
  await alice.getByLabel('Search reservations').fill(ref)
  const row = alice.getByRole('row').filter({ hasText: ref })
  await expect(row).toContainText('Active')

  await row.getByRole('button', { name: /^Issue RS-/ }).click()
  await expect(row).toContainText('Fulfilled')
  await expect(row.getByRole('button', { name: /^Issue RS-/ })).toHaveCount(0)
})
