import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Written against the dev admin user (alice has every permission). Not yet run.
test('a supplier CSV is checked, a bad row blocks the import, and the fixed file imports', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const stamp = Date.now().toString().slice(-8)
  const good = `IMP${stamp}A`
  const other = `IMP${stamp}B`

  await alice.goto('/imports')
  await alice.getByLabel('Or paste it here (first line is the header)').fill(
    `code,name,email\n${good},Good Co,good@example.com\n${other},Bad Co,not-an-email\n`)
  await alice.getByRole('button', { name: 'Check file' }).click()
  await expect(alice.getByText(/1 problem found. Nothing was imported./)).toBeVisible()
  await expect(alice.getByRole('table', { name: 'Problems found' }).getByRole('cell', { name: other })).toBeVisible()
  await expect(alice.getByRole('button', { name: /Import 2 rows/ })).toBeDisabled()

  await alice.getByLabel('Or paste it here (first line is the header)').fill(
    `code,name,email\n${good},Good Co,good@example.com\n${other},Other Co,other@example.com\n`)
  await alice.getByRole('button', { name: 'Check file' }).click()
  await expect(alice.getByText('No problems found')).toBeVisible()
  await alice.getByRole('button', { name: /Import 2 rows/ }).click()
  await expect(alice.getByText('Import complete')).toBeVisible()
  await expect(alice.getByRole('cell', { name: 'Completed' }).first()).toBeVisible()

  await alice.goto('/suppliers')
  await expect(alice.getByRole('cell', { name: good, exact: true })).toBeVisible()
})
