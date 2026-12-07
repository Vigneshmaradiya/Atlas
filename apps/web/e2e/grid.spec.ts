import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('purchase order grid sorts on the server and hides columns', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  // A fresh database has no orders and spec files run in name order, so make two drafts here.
  for (const n of [1, 2]) {
    await page.goto('/purchase-orders/new')
    await page.getByLabel('Notes').fill(`grid ${Date.now()} ${n}`)
    await page.getByLabel('Quantity 1').fill('1')
    await page.getByLabel('Unit price 1').fill('1')
    await page.getByRole('button', { name: 'Create draft' }).click()
    await expect(page.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  }
  await page.goto('/purchase-orders')
  const numbers = () => page.locator('tbody tr td:first-child').allTextContents()
  const sortReq = page.waitForRequest((r) => r.url().includes('sort=number') && r.url().includes('dir=asc'))
  await page.getByRole('button', { name: 'Number' }).click()
  await sortReq
  await expect(page.getByRole('columnheader', { name: 'Number' })).toHaveAttribute('aria-sort', 'ascending')
  // Rows follow the response, not the click, so wait for them.
  await expect.poll(async () => { const n = await numbers(); return n.join() === [...n].sort().join() }).toBe(true)
  await page.getByRole('button', { name: 'Number' }).click()
  await expect(page.getByRole('columnheader', { name: 'Number' })).toHaveAttribute('aria-sort', 'descending')
  // The column picker hides a column.
  await page.getByRole('button', { name: 'Columns' }).click()
  await page.getByRole('menuitemcheckbox', { name: 'Supplier' }).click()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('columnheader', { name: 'Supplier' })).toHaveCount(0)
  await page.context().close()
})

test('status tabs filter the list and the search box clears', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/purchase-orders')
  await page.getByRole('tab', { name: /^Draft/ }).click()
  await expect(page.getByRole('tab', { name: /^Draft/ })).toHaveAttribute('aria-selected', 'true')
  await expect(page).toHaveURL(/purchase-orders/)
  // Every visible row is a draft once the filtered response arrives.
  await expect.poll(async () => {
    const badges = await page.locator('tbody tr td:nth-child(5)').allTextContents()
    return badges.length > 0 && badges.every((t) => t.trim() === 'Draft')
  }).toBe(true)

  const search = page.getByLabel('Search purchase orders')
  await search.fill('PO-000001')
  await expect(page.getByRole('button', { name: 'Clear search' })).toBeVisible()
  await page.getByRole('button', { name: 'Clear search' }).click()
  await expect(search).toHaveValue('')
  await page.context().close()
})

test('row density toggles, is remembered after a reload, and toggles back', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.goto('/purchase-orders')
  const row = page.locator('tbody tr').first()
  await expect(row).toBeVisible()
  const comfortable = (await row.boundingBox())!.height
  await page.getByRole('button', { name: 'Compact rows' }).click()
  await expect(page.getByRole('button', { name: 'Compact rows' })).toHaveAttribute('aria-pressed', 'true')
  expect((await row.boundingBox())!.height).toBeLessThan(comfortable)
  await page.reload()
  await expect(page.getByRole('button', { name: 'Compact rows' })).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Compact rows' }).click()
  await expect(page.getByRole('button', { name: 'Compact rows' })).toHaveAttribute('aria-pressed', 'false')
  await page.context().close()
})
