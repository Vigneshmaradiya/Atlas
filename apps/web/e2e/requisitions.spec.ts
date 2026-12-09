import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('alice raises a requisition, carol approves it, and a buyer converts it into a draft order', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Requisitions' }).click()
  await alice.getByRole('link', { name: 'New requisition' }).click()
  const why = `need ${Date.now()}`
  await alice.getByLabel('Reason').fill(why)
  await alice.getByLabel('Quantity 1').fill('3')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PR-\d+ draft/i })).toBeVisible()
  const number = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PR-\d+/)![0]
  await alice.getByRole('button', { name: 'Submit for approval' }).click()
  await expect(alice.getByRole('heading', { name: /submitted/i })).toBeVisible()

  // The creator cannot approve their own: the server says why.
  await alice.getByRole('button', { name: 'Approve' }).click()
  await expect(alice.getByText(/segregation of duties/i)).toBeVisible()

  // carol, a different person, approves.
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: /approved/i })).toBeVisible()

  await carol.getByRole('button', { name: 'Convert to purchase order' }).click()
  const dialog = carol.getByRole('dialog')
  await dialog.getByLabel('Unit price 1').fill('12.5')
  await dialog.getByRole('button', { name: 'Create draft order' }).click()
  await expect(carol.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await expect(carol.getByText(`From requisition ${number}`)).toBeVisible()

  // The requisition now points at the order and is final.
  await alice.reload()
  await expect(alice.getByRole('heading', { name: /converted/i })).toBeVisible()
  await expect(alice.getByRole('link', { name: /PO-\d+/ })).toBeVisible()
})

test('a requisition can be rejected with a reason the requester sees', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.goto('/requisitions/new')
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await alice.getByRole('button', { name: 'Submit for approval' }).click()
  await expect(alice.getByRole('heading', { name: /submitted/i })).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Reject' }).click()
  await carol.getByLabel('Reason').fill('Use stock from the other site')
  await carol.getByRole('dialog').getByRole('button', { name: 'Reject' }).click()
  await expect(carol.getByRole('heading', { name: /rejected/i })).toBeVisible()
  await alice.reload()
  await expect(alice.getByText('Use stock from the other site')).toBeVisible()
})

// Only alice and carol exist in the Acme tenant, so the second approval itself is covered by the Rust tests; this checks
// the threshold, the progress shown, and that one person cannot approve twice.
test('above the threshold a requisition needs a second approver, and the first cannot give both', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.goto('/approval-policy')
  await alice.getByLabel('Two approvals from (estimated amount)').fill('1000')
  await alice.getByRole('button', { name: 'Save requisition policy' }).click()
  await expect(alice.getByText(/needs two different approvers/i)).toBeVisible()
  try {
    await carol.goto('/requisitions/new')
    await carol.getByLabel('Estimated amount').fill('5000')
    await carol.getByLabel('Quantity 1').fill('2')
    await carol.getByRole('button', { name: 'Create draft' }).click()
    await carol.getByRole('button', { name: 'Submit for approval' }).click()
    await expect(carol.getByRole('heading', { name: /submitted/i })).toBeVisible()
    await expect(carol.getByText('Approval 0 of 2')).toBeVisible()

    await alice.goto(carol.url())
    await alice.getByRole('button', { name: 'Approve' }).click()
    await expect(alice.getByText('Approval 1 of 2')).toBeVisible()
    await expect(alice.getByRole('heading', { name: /submitted/i })).toBeVisible()
    await expect(alice.getByRole('button', { name: 'Approve' })).toBeHidden()
  } finally {
    await alice.goto('/approval-policy')
    await alice.getByRole('button', { name: 'Restore default' }).last().click()
    await expect(alice.getByText(/No threshold is set/i)).toBeVisible()
  }
})
