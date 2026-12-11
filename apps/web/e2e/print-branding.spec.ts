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
