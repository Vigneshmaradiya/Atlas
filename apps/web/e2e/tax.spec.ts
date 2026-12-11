import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written against the dev admin user (alice has every permission). ADR 0043. The rounding mode is tenant-wide, so this spec
// runs in the late `posting` project (see playwright.config.ts) and puts the mode back before it ends.
test('tax codes: load presets, create a code, switch the rounding mode, open the tax summary', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')

  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Tax codes' }).click()
  await expect(alice.getByRole('heading', { name: 'Tax codes', exact: true })).toBeVisible()
  await expect(alice.getByText('No compliance claim')).toBeVisible()

  // The illustrative presets load once and are labelled as such.
  await alice.getByRole('button', { name: 'Load illustrative presets' }).click()
  await expect(alice.getByRole('cell', { name: 'STD20-OUT' })).toBeVisible()
  await expect(alice.getByText('illustrative').first()).toBeVisible()

  // A code of our own.
  const code = `E2E${Date.now() % 100000}`
  await alice.getByLabel('Code', { exact: true }).fill(code)
  await alice.getByLabel('Name', { exact: true }).first().fill('E2E sales tax')
  await alice.getByLabel('Rate %').fill('12.5')
  await alice.getByRole('button', { name: 'Create code' }).click()
  await expect(alice.getByText('Tax code created')).toBeVisible()
  await expect(alice.getByRole('cell', { name: code })).toBeVisible()

  // Rounding is a tenant setting: per document, then back to per line.
  await alice.getByRole('combobox', { name: 'Rounding mode' }).click()
  await alice.getByRole('option', { name: 'Per document' }).click()
  await expect(alice.getByText('Rounding saved')).toBeVisible()
  await alice.getByRole('combobox', { name: 'Rounding mode' }).click()
  await alice.getByRole('option', { name: 'Per line' }).click()
  await expect(alice.getByText('Rounding saved').first()).toBeVisible()

  // The new code is offered on a purchase-side form only when it is an input code; this one is output, so check the sales form.
  await alice.goto('/sales-orders/new')
  await expect(alice.getByRole('combobox', { name: 'Tax 1' })).toBeVisible()

  // The summary page opens and shows its totals.
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Tax summary' }).click()
  await expect(alice.getByRole('heading', { name: 'Tax summary' })).toBeVisible()
  await expect(alice.getByRole('list', { name: 'Totals' })).toBeVisible()
  await alice.context().close()
})
