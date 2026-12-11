import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator activates a purchase order workflow, tries it, and a document shows its approval timeline', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Workflows' }).click()
  await expect(carol.getByRole('heading', { name: 'Workflows' })).toBeVisible()
  await carol.getByRole('button', { name: /^Purchase order/ }).click()

  // Step 1 is approved by anyone holding the Approver role; step 2 only applies from 5000 and needs the same role.
  await carol.getByRole('combobox', { name: 'Step 1 role' }).click()
  await carol.getByRole('option', { name: 'Approver' }).click()
  await carol.getByRole('button', { name: 'Add step' }).click()
  await carol.getByLabel('Step 2 amount from').fill('5000')
  await carol.getByRole('combobox', { name: 'Step 2 role' }).click()
  await carol.getByRole('option', { name: 'Approver' }).click()
  await carol.getByRole('button', { name: /^Activate as version/ }).click()
  await expect(carol.getByText(/is active since/)).toBeVisible()

  // The dry run says which steps a document of this size would need.
  await carol.getByLabel('Amount', { exact: true }).fill('100')
  await carol.getByRole('button', { name: 'Explain' }).click()
  const explanation = carol.getByRole('list', { name: 'Explanation' })
  await expect(explanation).toContainText('Step 1')
  await expect(explanation.getByRole('listitem').nth(1)).toContainText('not needed')

  // An order created under it shows the workflow's timeline on its page.
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
  await alice.getByLabel('Notes').fill(`workflow ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await expect(alice.getByRole('region', { name: 'Approval timeline' })).toContainText('Step 1')

  // Leave the tenant as found: no active workflow.
  await carol.getByRole('button', { name: 'Switch off' }).click()
  await expect(carol.getByText(/No workflow is active/)).toBeVisible()
})
