import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('on a list, / finds the search box, j and k move a highlight and Enter opens the row', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Suppliers' }).click()
  for (const n of [1, 2]) { // the list needs at least two rows to move between
    await page.getByRole('button', { name: 'Add supplier' }).click()
    await page.getByLabel('Code').fill(`KB${n}${stamp}`.slice(0, 20))
    await page.getByLabel('Name', { exact: true }).fill(`Keys ${n} ${stamp}`)
    await page.getByRole('dialog').getByRole('button', { name: 'Add supplier' }).click()
    await expect(page.getByRole('dialog')).toBeHidden()
  }
  const rows = page.locator('main tbody tr')
  await expect(rows.first()).toBeVisible()
  const marked = page.locator('tr[data-cursor="true"]')

  await page.locator('body').click({ position: { x: 5, y: 5 } }) // nothing focused
  await page.keyboard.press('j')
  await expect(marked).toHaveCount(1)
  await expect(rows.nth(0)).toHaveAttribute('data-cursor', 'true')
  await page.keyboard.press('j')
  await expect(rows.nth(1)).toHaveAttribute('data-cursor', 'true')
  await page.keyboard.press('k')
  await expect(rows.nth(0)).toHaveAttribute('data-cursor', 'true')

  await page.keyboard.press('/') // typing in the search box must not move the highlight
  await expect(page.getByLabel('Search suppliers')).toBeFocused()
  await page.keyboard.type('jk')
  await expect(page.getByLabel('Search suppliers')).toHaveValue('jk')
  await page.getByLabel('Search suppliers').fill('')
  await page.keyboard.press('Escape')

  await page.locator('body').click({ position: { x: 5, y: 5 } })
  await page.keyboard.press('j')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/\/suppliers\/[0-9a-f-]{36}$/)
  await page.context().close()
})
