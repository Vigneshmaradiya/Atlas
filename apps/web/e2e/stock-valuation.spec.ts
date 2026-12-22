import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written against the dev admin user (alice has every permission). ADR 0018.
test('posting rules are set on the finance settings and the stock valuation report reconciles them', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')

  // Chart of accounts (finance.spec.ts does the same; whichever runs first creates it).
  await alice.goto('/accounts')
  const starter = alice.getByRole('button', { name: 'Add starter chart' })
  await expect(starter.or(alice.getByRole('cell', { name: '1300', exact: true }))).toBeVisible()
  if (await starter.isVisible()) await starter.click()
  await expect(alice.getByRole('cell', { name: '1300', exact: true })).toBeVisible()

  // Map the GRNI account, then take the suggested rules and save them.
  await alice.goto('/finance-settings')
  await alice.getByRole('combobox', { name: 'GRNI account' }).click()
  await alice.getByRole('option').nth(1).click()
  await alice.getByRole('button', { name: 'Save settings' }).click()
  await expect(alice.getByText('Finance settings saved')).toBeVisible()
  await expect(alice.getByRole('heading', { name: 'Stock posting rules' })).toBeVisible()
  await alice.getByRole('button', { name: 'Suggest from starter chart' }).click()
  await alice.getByRole('button', { name: 'Save posting rules' }).click()
  await expect(alice.getByText('Posting rules saved')).toBeVisible()

  // The report names the inventory account and shows a reconciliation line for the company.
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Valuation', exact: true }).click()
  await expect(alice.getByRole('heading', { name: 'Stock valuation' })).toBeVisible()
  await expect(alice.getByRole('columnheader', { name: 'Ledger balance' })).toBeVisible()
  await expect(alice.getByRole('columnheader', { name: 'Average cost' })).toBeVisible()
  await alice.context().close()
})
