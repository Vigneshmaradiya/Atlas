import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written but NOT run against the dev stack (ADR 0031). It assumes the seeded dev data has an approved, received purchase
// order, an open fiscal period covering today, the starter chart, and the account mapping set under finance settings
// (PUT /finance/account-settings). Atlas makes no compliance claim for any country's accounting rules.
test('a supplier invoice is entered by one person, matched, posted by another, then paid in part', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const number = `E2E-${Date.now()}`

  // Alice enters a draft against the first invoiceable order.
  await alice.goto('/supplier-invoices/new')
  await alice.getByLabel('Supplier invoice number').fill(number)
  await alice.getByLabel(/Quantity line 1/).fill('1')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /SI-\d+/ })).toBeVisible()
  await expect(alice.getByText('Draft')).toBeVisible()
  await expect(alice.getByRole('region', { name: /Three-way match/ })).toBeVisible()

  // Segregation: the person who entered it cannot post it; a second person does.
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByRole('alert')).toContainText(/cannot post/i)
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()
  await expect(carol.getByRole('link', { name: 'posting entry' })).toBeVisible()

  // A partial payment: entered by alice, posted by carol; the invoice keeps an open balance.
  await alice.goto('/supplier-payments')
  await alice.getByLabel(/Amount for SI-/).first().fill('0.01')
  await alice.getByRole('button', { name: 'Save draft payment' }).click()
  await carol.goto('/supplier-payments')
  await carol.getByRole('button', { name: /Post payment PAY-/ }).first().click()
  await expect(carol.getByText('Posted').first()).toBeVisible()

  // The aging report lists the open invoice.
  await carol.goto('/payables-aging')
  await expect(carol.getByRole('heading', { name: 'Payables aging' })).toBeVisible()
  await expect(carol.getByRole('cell', { name: number })).toBeVisible()
})
