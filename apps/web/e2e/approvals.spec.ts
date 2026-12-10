import { expect, test, type Page } from '@playwright/test'
import { loginAs } from './auth.js'

/** Pages through My inbox (oldest first) and says whether the order is listed. A short inbox has no pager at all. */
async function listed(page: Page, number: string) {
  const next = page.getByRole('button', { name: 'Next', exact: true })
  await expect(page.getByText('Nothing is waiting for you').or(next)).toBeVisible()
  for (;;) {
    // After a mutation the cached list shows first while the fresh one loads: wait for the fresh rows.
    await expect(page.locator('[aria-busy=true]')).toHaveCount(0)
    if ((await page.getByRole('link', { name: number }).count()) > 0) return true
    if ((await next.count()) === 0 || !(await next.isEnabled())) return false
    const range = page.getByText(/\d+ to \d+ of \d+/)
    const before = await range.innerText()
    await next.click()
    await expect(range).not.toHaveText(before)
    await expect(page.locator('[aria-busy=true]')).toHaveCount(0) // the next page's rows have arrived
  }
}

test('an approver finds an order in My inbox and approves it from there; the creator never sees it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  // Not the first supplier: other specs create and deactivate suppliers that sort first.
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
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
  expect(await listed(carol, number)).toBe(true) // oldest first, so on a busy dev database it is on a later page
  await carol.getByRole('link', { name: number }).click()
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()
  await expect(carol.getByRole('region', { name: 'Approvals' })).toContainText('Approved by')

  await carol.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'My inbox' }).click()
  await expect(carol.getByRole('heading', { name: 'My inbox' })).toBeVisible()
  expect(await listed(carol, number)).toBe(false)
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
    await expect(page.locator('#main').getByRole('alert')).toContainText(/decrease/i)
  } finally {
    await page.reload()
    await expect(page.getByText(/No policy is set|Orders are approved in the steps/)).toBeVisible()
    const restore = page.getByRole('button', { name: 'Restore default' })
    if (await restore.isVisible()) await restore.click()
    await expect(page.getByText(/No policy is set/)).toBeVisible()
  }
})

test('an approver sends an order back with a reason; the creator sees it, edits, and it can be approved again', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(`send back ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const url = alice.url()

  await carol.goto(url)
  await expect(carol.getByRole('button', { name: 'Send back' })).toBeVisible()
  await expect(alice.getByRole('button', { name: 'Send back' })).toHaveCount(0) // the creator cannot decide their own order
  await carol.getByRole('button', { name: 'Send back' }).click()
  const dialog = carol.getByRole('dialog')
  await dialog.getByRole('button', { name: 'Send back' }).click() // empty reason is explained under the field
  await expect(carol.locator('#send-back-reason-error')).toBeVisible()
  await dialog.getByLabel('Reason').fill('Unit price looks too low')
  await dialog.getByRole('button', { name: 'Send back' }).click()
  await expect(carol.getByText(/Sent back by .*Unit price looks too low/)).toBeVisible()
  await expect(carol.getByRole('button', { name: 'Approve' })).toBeDisabled()

  await alice.reload()
  await expect(alice.getByText(/Sent back by .*Unit price looks too low/)).toBeVisible()
  await alice.getByRole('link', { name: 'Edit' }).click()
  await alice.getByLabel('Unit price 1').fill('12')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await expect(alice.getByText(/Sent back by/)).toHaveCount(0)

  await carol.reload()
  await expect(carol.getByText(/Sent back by/)).toHaveCount(0)
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: /PO-\d+ approved/i })).toBeVisible()
})
