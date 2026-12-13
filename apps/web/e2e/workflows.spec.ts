import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator activates a purchase order workflow, tries it, and a document shows its approval timeline', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Workflows' }).click()
  await expect(carol.getByRole('heading', { name: 'Workflows' })).toBeVisible()
  await carol.getByRole('button', { name: /^Purchase order/ }).click()

  // Step 1 is approved by anyone holding the Approver role; step 2 only applies from 5000 and needs the same role.
  // Each choice waits for its list to close: a list still fading out would otherwise be found again by the next step's option.
  await carol.getByRole('combobox', { name: 'Step 1 role' }).click()
  await carol.getByRole('option', { name: 'Approver' }).click()
  await expect(carol.getByRole('listbox')).toHaveCount(0)
  await carol.getByRole('button', { name: 'Add step' }).click()
  await carol.getByLabel('Step 2 amount from').fill('5000')
  await carol.getByRole('combobox', { name: 'Step 2 role' }).click()
  await carol.getByRole('option', { name: 'Approver' }).click()
  await expect(carol.getByRole('listbox')).toHaveCount(0)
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

// Same file as the test above on purpose: both switch a workflow on for the whole organisation, and one file runs in one worker.
test('an administrator starts from an example, activates it, and reads it back as plain sentences', async ({ browser }) => {
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Workflows' }).click()
  await carol.getByRole('button', { name: /^Purchase order/ }).click()

  // The guide explains the page, and says why step 1 has no condition.
  await expect(carol.getByRole('region', { name: 'Guide: Workflows' })).toContainText('Step 1 applies to every document')
  await expect(carol.getByText(/Step 1 has no condition because it applies to every purchase order/)).toBeVisible()

  // An example only fills in the steps; the sentences show what it would mean before anything is saved.
  await carol.getByRole('button', { name: 'Use this example: Second approver above an amount' }).click()
  await expect(carol.getByLabel('Step 2 amount from')).toHaveValue('10000')
  const plain = carol.getByRole('list', { name: 'Workflow in plain words' })
  await expect(plain.getByRole('listitem')).toHaveCount(2)
  await expect(plain).toContainText('Every purchase order needs approval from any one holder of the Approver role.')
  await expect(plain).toContainText(/Purchase orders of 10,000 [A-Z]{3} or more also need approval from any one holder of the Admin role\./)

  try {
    await carol.getByRole('button', { name: /^Activate as version/ }).click()
    await expect(carol.getByText(/is active since/)).toBeVisible()
    // Saved: the sentences now describe the active version, and in-flight documents are called out.
    await expect(carol.getByText(/The active version \d+\./)).toBeVisible()
    await expect(plain).toContainText('Purchase orders of 10,000')
    await expect(carol.getByText('Documents already waiting keep their version')).toBeVisible()
  } finally {
    const off = carol.getByRole('button', { name: 'Switch off' })
    if (await off.isVisible()) await off.click()
    await expect(carol.getByText(/No workflow is active/)).toBeVisible()
  }
})
