import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an approver finds an order in My inbox and approves it from there; the creator never sees it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  await alice.getByLabel('Notes').fill(`inbox ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const number = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]
  // The server explains why the creator cannot act.
  await expect(alice.getByRole('button', { name: 'Approve' })).toBeDisabled()
  await expect(alice.getByText(/segregation of duties/i)).toBeVisible()
  await expect(alice.getByRole('region', { name: 'Approvals' })).toContainText('Waiting')

  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'My inbox' }).click()
  await expect(carol.getByRole('heading', { name: 'My inbox' })).toBeVisible()
  await carol.getByRole('link', { name: number }).click()
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()
  await expect(carol.getByRole('region', { name: 'Approvals' })).toContainText('Approved by')

  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'My inbox' }).click()
  await expect(carol.getByRole('link', { name: number })).toHaveCount(0)
})

test('an administrator sets a two-step policy and restores the default', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Approval policy' }).click()
  await expect(page.getByRole('heading', { name: 'Approval policy' })).toBeVisible()
  await expect(page.getByText(/No policy is set|Orders are approved in the steps/)).toBeVisible()
  if (await page.getByRole('button', { name: 'Restore default' }).isVisible()) { // a failed earlier run may have left one
    await page.getByRole('button', { name: 'Restore default' }).click()
    await expect(page.getByText(/No policy is set/)).toBeVisible()
  }
  try {
    await page.getByRole('button', { name: 'Add step' }).click()
    // Far above anything other specs create, so their orders keep needing one approval.
    await page.getByLabel('Order total from (step 2)').fill('900000000')
    await page.getByRole('button', { name: 'Save policy' }).click()
    await expect(page.getByText('Approval policy saved')).toBeVisible()
    await page.reload()
    await expect(page.getByLabel('Order total from (step 2)')).toHaveValue('900000000.00')
    // A first step above zero is refused by the server and shown, not swallowed.
    await page.getByRole('button', { name: 'Add step' }).click()
    await page.getByLabel('Order total from (step 3)').fill('5')
    await page.getByRole('button', { name: 'Save policy' }).click()
    await expect(page.getByRole('alert')).toContainText(/decrease/i)
  } finally {
    await page.reload()
    await expect(page.getByText(/No policy is set|Orders are approved in the steps/)).toBeVisible()
    const restore = page.getByRole('button', { name: 'Restore default' })
    if (await restore.isVisible()) await restore.click()
    await expect(page.getByText(/No policy is set/)).toBeVisible()
  }
})
