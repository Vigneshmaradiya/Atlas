import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an unauthenticated visitor only sees the sign-in screen', async ({ page }) => {
  await page.goto('/purchase-orders')
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Purchase orders' })).toHaveCount(0)
})

// The Phase 2 milestone, through the real UI: alice creates, carol approves, goods arrive in two
// deliveries, stock and history show it. Notes are unique so repeated runs never collide.
test('order -> approve (by someone else) -> receive in two parts -> stock', async ({ browser }) => {
  const note = `e2e ${Date.now()}`
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')

  // Alice creates a draft for 4 of the first product and 2 of the second.
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  // Not the first supplier: other specs create and deactivate suppliers that sort first.
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
  await alice.getByLabel('Notes').fill(note)
  await alice.getByLabel('Quantity 1').fill('4')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByLabel('Tax % 1').fill('18')
  await alice.getByRole('button', { name: 'Add line' }).click()
  await alice.getByRole('combobox', { name: 'Product 2' }).click()
  await alice.getByRole('option').nth(1).click()
  await alice.getByLabel('Quantity 2').fill('2')
  await alice.getByLabel('Unit price 2').fill('0.5')
  await alice.getByRole('button', { name: 'Create draft' }).click()

  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const number = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]
  // 4 x 10 = 40.00 + 18% = 7.20 ; 2 x 0.5 = 1.00 ; total 48.20
  await expect(alice.getByLabel('Order totals')).toContainText('48.20')

  // Segregation of duties: the creator cannot approve.
  await expect(alice.getByRole('button', { name: 'Approve' })).toBeDisabled()

  // Carol finds the order and approves it.
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await carol.getByLabel('Search purchase orders').fill(number)
  await carol.getByRole('link', { name: number }).click()
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()

  // First delivery: only part of line 1.
  await carol.getByLabel('Receive quantity 1').fill('1.5')
  await carol.getByLabel('Receipt notes').fill('first truck')
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} partially received`, 'i') })).toBeVisible()
  await expect(carol.getByRole('cell', { name: 'GR-' }).first()).toBeVisible()

  // Over-receipt is refused by the server and the page says why; the order is unchanged.
  await carol.getByLabel('Receive quantity 1').fill('9')
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByText(/only 2.5 left to receive/)).toBeVisible()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} partially received`, 'i') })).toBeVisible()

  // Second delivery completes the order.
  await carol.getByLabel('Receive quantity 1').fill('2.5')
  await carol.getByLabel('Receive quantity 2').fill('2')
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} received`, 'i') })).toBeVisible()
  await expect(carol.getByRole('button', { name: 'Receive' })).toHaveCount(0)
  await expect(carol.getByRole('cell', { name: /^GR-/ })).toHaveCount(2)

  // Stock history shows the three movements this order caused, newest first.
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Stock' }).click()
  await carol.getByRole('tab', { name: 'Movement history' }).click()
  await expect(carol.getByRole('cell', { name: '+2.0000 KG' }).first()).toBeVisible()
  await expect(carol.getByRole('cell', { name: '+2.5000 KG' }).first()).toBeVisible()
  await expect(carol.getByRole('cell', { name: '+1.5000 KG' }).first()).toBeVisible()

  // The second delivery was a mistake: reverse it. The order goes back to partially received and the
  // ledger gains counter-movements (the original rows stay).
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await carol.getByLabel('Search purchase orders').fill(number)
  await carol.getByRole('link', { name: number }).click()
  await carol.getByRole('button', { name: 'Reverse' }).first().click() // newest receipt first
  await carol.getByLabel('Reversal reason').fill('wrong truck')
  await carol.getByRole('button', { name: 'Confirm reversal' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} partially received`, 'i') })).toBeVisible()
  await expect(carol.getByText('wrong truck')).toBeVisible()
  await expect(carol.getByRole('button', { name: 'Reverse' })).toHaveCount(1) // only the first receipt is left
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Stock' }).click()
  await carol.getByRole('tab', { name: 'Movement history' }).click()
  await expect(carol.getByRole('cell', { name: '-2.0000 KG' }).first()).toBeVisible()
  await expect(carol.getByRole('cell', { name: '-2.5000 KG' }).first()).toBeVisible()
  await expect(carol.getByRole('cell', { name: /reversal/ }).first()).toBeVisible()

  // A reorder level far above what is on hand puts the product on the "Needs reordering" list straight away.
  await carol.getByRole('tab', { name: 'Reorder levels' }).click()
  await carol.getByRole('button', { name: 'Set reorder level' }).click()
  await carol.getByRole('combobox', { name: 'Product' }).click()
  await carol.getByRole('option', { name: /NUT-M8/ }).click()
  await carol.getByRole('dialog').getByLabel('Reorder level', { exact: true }).fill('1000000')
  await carol.getByRole('button', { name: 'Save level' }).click()
  await expect(carol.getByRole('row', { name: /NUT-M8.*1000000\.0000 KG/ })).toBeVisible()

  await alice.context().close()
  await carol.context().close()
})
