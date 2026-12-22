import { expect, test, type Page } from '@playwright/test'
import { loginAs } from './auth.js'

// A real 1x1 PNG.
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64')

async function openProfile(page: Page) {
  await page.getByRole('button', { name: /Account menu/ }).click()
  await page.getByRole('menuitem', { name: 'Profile' }).click()
  await expect(page.getByRole('heading', { name: 'Signature' })).toBeVisible()
}

test('signatures print under Prepared by and Authorised by for the people who prepared and approved, and name only without one', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')

  // Alice uploads an image; a wrong type is refused by the server and shown.
  await openProfile(alice)
  await alice.getByLabel('Or upload an image').setInputFiles({ name: 'x.gif', mimeType: 'image/gif', buffer: Buffer.from('GIF89a....') })
  await expect(alice.locator('#main').getByRole('alert')).toContainText('PNG or JPEG')
  await alice.getByLabel('Or upload an image').setInputFiles({ name: 'sig.png', mimeType: 'image/png', buffer: PNG })
  await expect(alice.getByRole('img', { name: 'Your current signature' })).toBeVisible()

  // Carol draws hers.
  await openProfile(carol)
  const pad = carol.getByTestId('signature-pad')
  await pad.scrollIntoViewIfNeeded()
  const box = (await pad.boundingBox())!
  await carol.mouse.move(box.x + 20, box.y + 40)
  await carol.mouse.down()
  await carol.mouse.move(box.x + 120, box.y + 100, { steps: 8 })
  await carol.mouse.move(box.x + 220, box.y + 50, { steps: 8 })
  await carol.mouse.up()
  await carol.getByRole('button', { name: 'Save drawn signature' }).click()
  await expect(carol.getByRole('img', { name: 'Your current signature' })).toBeVisible()

  // Alice creates a purchase order; Carol approves it.
  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
  await alice.getByLabel('Notes').fill(`signed ${Date.now()}`)
  await alice.getByLabel('Quantity 1').fill('1')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  const heading = alice.getByRole('heading', { name: /PO-\d+ draft/i })
  await expect(heading).toBeVisible()
  const number = /PO-\d+/.exec((await heading.textContent()) ?? '')?.[0] ?? ''
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()

  // The print sheet shows both signatures with names, each under its own line.
  await alice.reload()
  await expect(alice.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()
  await alice.emulateMedia({ media: 'print' })
  const sheet = alice.getByTestId('print-sheet')
  const signs = sheet.locator('.ps-signs > div')
  await expect(signs.nth(0).locator('img')).toHaveCount(1)
  await expect(signs.nth(0)).toContainText('Prepared by')
  await expect(signs.nth(0)).toContainText(/alice/i)
  await expect(signs.nth(1).locator('img')).toHaveCount(1)
  await expect(signs.nth(1)).toContainText('Authorised by')
  await expect(signs.nth(1)).toContainText(/carol/i)

  // Carol removes her signature: the name stays on the order, the image goes.
  await openProfile(carol)
  await carol.getByRole('button', { name: 'Remove signature' }).click()
  await expect(carol.getByText('No signature')).toBeVisible()
  await alice.emulateMedia({ media: 'screen' })
  await alice.reload()
  await expect(alice.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()
  await alice.emulateMedia({ media: 'print' })
  await expect(signs.nth(1)).toContainText(/carol/i)
  await expect(signs.nth(1).locator('img')).toHaveCount(0)
  await expect(signs.nth(0).locator('img')).toHaveCount(1)
})

// ---- the same blocks on the other documents -----------------------------------------------------------------------------

async function uploadOwnSignature(page: Page) {
  await openProfile(page)
  await page.getByLabel('Or upload an image').setInputFiles({ name: 'sig.png', mimeType: 'image/png', buffer: PNG })
  await expect(page.getByRole('img', { name: 'Your current signature' })).toBeVisible()
}

/** The print sheet's signature lines; turns on print media first. */
async function signLines(page: Page) {
  await page.emulateMedia({ media: 'print' })
  const sheet = page.getByTestId('print-sheet')
  await expect(sheet).toBeVisible()
  return sheet.locator('.ps-signs > div')
}

/** A chart of accounts and an open period covering today, unless they exist (the finance specs do the same). */
async function financeSetup(page: Page) {
  await page.goto('/accounts')
  const starter = page.getByRole('button', { name: 'Add starter chart' })
  await expect(starter.or(page.getByRole('cell', { name: '1100', exact: true }))).toBeVisible()
  if (await starter.isVisible()) await starter.click()
  await expect(page.getByRole('cell', { name: '1100', exact: true })).toBeVisible()
  const today = new Date().toISOString().slice(0, 10)
  await page.goto('/fiscal-periods')
  await page.waitForLoadState('networkidle')
  if ((await page.getByRole('row').filter({ hasText: 'Open' }).count()) === 0) {
    await page.getByRole('button', { name: 'New period' }).click()
    const d = page.getByRole('dialog')
    await d.getByLabel('Name').fill(`e2e-sig-${Date.now()}`)
    await d.getByLabel('From').fill(`${today.slice(0, 4)}-01-01`)
    await d.getByLabel('To').fill(`${today.slice(0, 4)}-12-31`)
    await d.getByRole('button', { name: 'Add period' }).click()
    await d.waitFor({ state: 'hidden', timeout: 4000 }).catch(() => page.keyboard.press('Escape'))
  }
}

test('a requisition prints a blank approval line until it is approved, then the approver', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await uploadOwnSignature(alice)
  await alice.goto('/requisitions/new')
  await alice.getByLabel('Quantity 1').fill('2')
  // The approval-policy spec may have a threshold switched on while this runs; a small estimate needs one approval either way.
  const estimate = alice.getByLabel('Estimated amount')
  if (await estimate.isVisible()) await estimate.fill('1')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PR-\d+ draft/i })).toBeVisible()
  await alice.getByRole('button', { name: 'Submit for approval' }).click()
  await expect(alice.getByRole('heading', { name: /submitted/i })).toBeVisible()

  // Submitted, not approved: the requester signs, the approval line is only a labelled blank.
  await alice.emulateMedia({ media: 'screen' })
  let signs = await signLines(alice)
  await expect(signs).toHaveCount(2)
  await expect(signs.nth(0)).toContainText('Requested by')
  await expect(signs.nth(0)).toContainText(/alice/i)
  await expect(signs.nth(0).locator('img')).toHaveCount(1)
  await expect(signs.nth(1)).toContainText('Approved by')
  await expect(signs.nth(1).locator('.ps-sign-person')).toHaveCount(0)

  // Carol approves: her name and date appear on the approval line, from the approval itself.
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: /approved/i })).toBeVisible()
  await alice.emulateMedia({ media: 'screen' })
  await alice.reload()
  await expect(alice.getByRole('heading', { name: /approved/i })).toBeVisible()
  signs = await signLines(alice)
  await expect(signs.nth(1).locator('.ps-sign-person')).toHaveCount(1)
  await expect(signs.nth(1)).toContainText(/carol/i)
})

test('a journal entry prints who prepared it, who posted it and who reversed it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await financeSetup(alice)
  await alice.goto('/journal-entries/new')
  await alice.getByLabel('Memo').fill(`sig ${Date.now()}`)
  await alice.getByLabel('Debit 1').fill('25')
  await alice.getByLabel('Credit 2').fill('25')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /DRAFT-\w+/ })).toBeVisible()

  // A draft: prepared by alice, nothing posted, no reversal line at all.
  let signs = await signLines(alice)
  await expect(signs).toHaveCount(2)
  await expect(signs.nth(0)).toContainText(/alice/i)
  await expect(signs.nth(1)).toContainText('Posted by')
  await expect(signs.nth(1).locator('.ps-sign-person')).toHaveCount(0)
  await alice.emulateMedia({ media: 'screen' })

  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()
  await carol.getByRole('button', { name: 'Reverse' }).click()
  await expect(carol.getByText('Reverses')).toBeVisible()
  await alice.goto(carol.url())
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText('Posted').first()).toBeVisible()

  // The reversing entry: carol created (reversed) it, alice posted it.
  signs = await signLines(alice)
  await expect(signs.filter({ hasText: 'Reversed by' })).toContainText(/carol/i)
  await expect(signs.filter({ hasText: 'Posted by' })).toContainText(/alice/i)

  // The original names the same reverser.
  await alice.emulateMedia({ media: 'screen' })
  await carol.goto(alice.url())
  await carol.getByRole('link', { name: 'original entry' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()
  signs = await signLines(carol)
  await expect(signs).toHaveCount(3)
  await expect(signs.nth(0)).toContainText(/alice/i)
  await expect(signs.nth(1)).toContainText('Posted by')
  await expect(signs.nth(1)).toContainText(/carol/i)
  await expect(signs.nth(2)).toContainText('Reversed by')
  await expect(signs.nth(2)).toContainText(/carol/i)
})

test('a customer invoice prints its preparer and the person who posted it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await financeSetup(alice)
  await alice.goto('/finance-settings')
  for (const [label, code] of [['Receivable account', '1200'], ['Revenue account', '4100'], ['Bank account', '1100']] as const) {
    await alice.getByRole('combobox', { name: label }).click()
    await alice.getByRole('option', { name: new RegExp(`^${code}`) }).click()
  }
  await alice.getByRole('button', { name: 'Save settings' }).click()
  await expect(alice.getByText('Finance settings saved')).toBeVisible()

  await alice.goto('/sales-orders')
  await alice.waitForLoadState('networkidle') // the list must have loaded before we decide there is no delivered order
  const row = alice.getByRole('row').filter({ hasText: /delivered/i }).first()
  test.skip((await row.count()) === 0, 'no delivered sales order: needs stock from the procurement specs')
  await row.getByRole('link').first().click()
  await alice.getByRole('link', { name: 'Create invoice' }).click()
  await expect(alice.getByRole('heading', { name: 'New customer invoice' })).toBeVisible()
  const qty = alice.getByRole('textbox', { name: /^Quantity / }).first()
  await expect(qty).not.toHaveValue('')
  await qty.fill('1')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /DRAFT-\w+/ })).toBeVisible()

  let signs = await signLines(alice)
  await expect(signs).toHaveCount(2)
  await expect(signs.nth(0)).toContainText(/alice/i)
  await expect(signs.nth(1)).toContainText('Authorised by')
  await expect(signs.nth(1).locator('.ps-sign-person')).toHaveCount(0)
  await alice.emulateMedia({ media: 'screen' })

  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Unpaid').first()).toBeVisible()
  await alice.reload()
  await expect(alice.getByText('Unpaid').first()).toBeVisible()
  signs = await signLines(alice)
  await expect(signs.nth(1)).toContainText(/carol/i)
  await expect(signs.nth(0)).toContainText('Prepared by')
})
