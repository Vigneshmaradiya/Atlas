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
