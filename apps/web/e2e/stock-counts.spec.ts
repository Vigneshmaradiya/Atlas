import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('alice counts a warehouse, carol posts the differences, and alice cannot post her own count', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const why = `count ${Date.now()}`

  // Stock to count: one received order.
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(why)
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

  await alice.goto('/stock-counts/new')
  await alice.getByLabel('Reason').fill(why)
  await alice.getByRole('button', { name: 'Open count' }).click()
  await expect(alice.getByRole('heading', { name: /SC-\d+ open/i })).toBeVisible()
  await expect(alice.getByText(why)).toBeVisible()

  // Posting needs every line counted (carol finds it uncounted), and the opener cannot post.
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post differences' }).click()
  await expect(carol.getByText(/has not been counted/i)).toBeVisible()
  const inputs = alice.getByRole('textbox', { name: /^Counted \d+$/ })
  for (let i = 0, n = await inputs.count(); i < n; i++) await inputs.nth(i).fill('1000')
  await expect(alice.getByText('Unsaved counts')).toBeVisible()
  await alice.getByRole('button', { name: 'Save counts' }).click()
  await expect(alice.getByText('Unsaved counts')).toHaveCount(0)
  await alice.getByRole('button', { name: 'Post differences' }).click()
  await expect(alice.getByText(/segregation of duties/i)).toBeVisible()

  await carol.reload()
  await carol.getByRole('button', { name: 'Post differences' }).click()
  await expect(carol.getByRole('heading', { name: /SC-\d+ posted/i })).toBeVisible()
  await expect(carol.getByRole('button', { name: 'Post differences' })).toHaveCount(0)
})
