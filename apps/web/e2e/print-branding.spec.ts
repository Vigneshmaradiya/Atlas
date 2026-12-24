import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#1f4e79"/></svg>'

test('an administrator sets the letterhead and a purchase order prints with it, without the app around it', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const nav = page.getByRole('navigation', { name: 'Main' })
  const stamp = Date.now()

  await nav.getByRole('link', { name: 'Branding' }).click()
  await expect(page.getByRole('heading', { name: 'Branding' })).toBeVisible()
  // A logo with a script in it is refused; a plain one is stored.
  await page.getByLabel('Upload logo').setInputFiles({ name: 'bad.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg><script>alert(1)</script></svg>') })
  await expect(page.getByText(/scripts or outside references/)).toBeVisible()
  await page.getByLabel('Upload logo').setInputFiles({ name: 'logo.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(SVG) })
  await expect(page.getByRole('img', { name: 'Current logo' })).toBeVisible()
  await page.getByLabel('Legal name').fill(`Acme Print ${stamp} Pvt Ltd`)
  await page.getByLabel('Address').fill('1 Main Road\nChennai')
  await page.getByLabel('Tax or registration number').fill('GSTIN 33AAAAA0000A1Z5')
  await page.getByLabel('Footer text').fill('Registered office: Chennai')
  await page.getByLabel('Purchase order', { exact: true }).fill('Delivery within 14 days of this order.')
  await page.getByRole('button', { name: 'Save' }).click()
  await expect(page.getByText('Branding saved')).toBeVisible()

  await nav.getByRole('link', { name: 'Purchase orders' }).click()
  await page.getByRole('link', { name: 'New purchase order' }).click()
  await page.getByRole('combobox', { name: 'Supplier' }).click()
  await page.getByRole('option').last().click()
  await page.getByLabel('Notes').fill(`print ${stamp}`)
  await page.getByLabel('Quantity 1').fill('2')
  await page.getByLabel('Unit price 1').fill('10')
  await page.getByRole('button', { name: 'Create draft' }).click()
  const heading = page.getByRole('heading', { name: /PO-\d+ draft/i })
  await expect(heading).toBeVisible()
  const number = /PO-\d+/.exec((await heading.textContent()) ?? '')?.[0] ?? ''

  // On screen there is no print sheet; in print the sheet is the only thing shown.
  await expect(page.locator('#print-root')).toHaveCount(0)
  await page.emulateMedia({ media: 'print' })
  const sheet = page.getByTestId('print-sheet')
  await expect(sheet).toBeVisible()
  await expect(sheet).toContainText(`Acme Print ${stamp} Pvt Ltd`)
  await expect(sheet).toContainText('Chennai')
  await expect(sheet).toContainText('GSTIN 33AAAAA0000A1Z5')
  await expect(sheet.getByRole('heading', { name: 'Purchase order' })).toBeVisible()
  await expect(sheet).toContainText(number)
  await expect(sheet).toContainText('Delivery within 14 days of this order.')
  await expect(sheet).toContainText(`print ${stamp}`)
  await expect(sheet).toContainText('Registered office: Chennai')
  await expect(nav).toBeHidden()
  await expect(page.getByRole('button', { name: 'Print' })).toBeHidden()
  await page.emulateMedia({ media: 'screen' })
  await expect(page.locator('#print-root')).toHaveCount(0)
  await expect(nav).toBeVisible()
})

test('a goods receipt prints as its own sheet: supplier, order, lines, receiver; and without the app around it', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()

  await alice.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await alice.getByRole('link', { name: 'New purchase order' }).click()
  await alice.getByRole('combobox', { name: 'Supplier' }).click()
  await alice.getByRole('option').last().click()
  await alice.getByLabel('Quantity 1').fill('4')
  await alice.getByLabel('Unit price 1').fill('10')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  const heading = alice.getByRole('heading', { name: /PO-\d+ draft/i })
  await expect(heading).toBeVisible()
  const number = /PO-\d+/.exec((await heading.textContent()) ?? '')?.[0] ?? ''

  // The creator cannot approve their own order; Carol approves and receives part of it.
  const nav = carol.getByRole('navigation', { name: 'Main' })
  await nav.getByRole('link', { name: 'Purchase orders' }).click()
  await carol.getByLabel('Search purchase orders').fill(number)
  await carol.getByRole('link', { name: number }).click()
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} approved`, 'i') })).toBeVisible()
  await carol.getByLabel('Receive quantity 1').fill('3')
  await carol.getByLabel('Receipt notes').fill(`print ${stamp}`)
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByRole('heading', { name: new RegExp(`${number} partially received`, 'i') })).toBeVisible()

  // The headless browser has no print dialog: count the call instead, and keep the sheet on the page.
  type Counter = { printed: number }
  await carol.evaluate(() => { (window as unknown as Counter).printed = 0; window.print = () => { (window as unknown as Counter).printed++ } })
  await expect(carol.locator('[data-exclusive]')).toHaveCount(0)
  await carol.getByRole('button', { name: /^Print receipt GR-/ }).click()
  await carol.emulateMedia({ media: 'print' })
  // The order's own sheet is on the page too; in print only the receipt's (exclusive) sheet shows.
  const sheet = carol.locator('[data-testid="print-sheet"][data-exclusive]')
  await expect(sheet).toBeVisible()
  await expect(carol.getByTestId('print-sheet')).toHaveCount(2)
  await expect.poll(() => carol.evaluate(() => (window as unknown as Counter).printed)).toBe(1)
  await expect(sheet.getByRole('heading', { name: 'Goods receipt' })).toBeVisible()
  await expect(sheet).toContainText(/GR-\d+/)
  await expect(sheet).toContainText(number)
  await expect(sheet).toContainText('Supplier')
  await expect(sheet).toContainText(/\b3 \w+/) // the quantity received, with its unit
  await expect(sheet).toContainText(`print ${stamp}`)
  await expect(sheet).toContainText('Received by')
  await expect(nav).toBeHidden()
  await carol.screenshot({ path: 'test-results/goods-receipt-print.png' })
  await carol.emulateMedia({ media: 'screen' })
  await alice.context().close()
  await carol.context().close()
})
