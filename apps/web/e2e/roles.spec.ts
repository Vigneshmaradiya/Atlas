import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator builds, edits and deletes a custom role; built-in roles are read-only', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Roles' }).click()
  await expect(page.getByRole('heading', { name: 'Roles' })).toBeVisible()

  // Built-in roles offer Duplicate only.
  await page.getByRole('row', { name: /viewer/i }).getByRole('button', { name: /^Actions for/ }).click()
  await expect(page.getByRole('menuitem', { name: 'Duplicate' })).toBeVisible()
  await expect(page.getByRole('menuitem', { name: 'Edit' })).toHaveCount(0)
  await page.keyboard.press('Escape')

  const name = `Planner ${Date.now()}`
  await page.getByRole('button', { name: 'New role' }).click()
  await page.getByLabel('Name', { exact: true }).fill(name)
  await page.getByRole('checkbox', { name: 'stock.read' }).click()
  await page.getByRole('checkbox', { name: 'product.read' }).click()
  await page.getByRole('button', { name: 'Save role' }).click()
  const row = page.getByRole('row', { name: new RegExp(name) })
  await expect(row).toContainText('2')

  await row.getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Edit' }).click()
  await page.getByRole('checkbox', { name: 'product.read' }).click()
  await page.getByRole('button', { name: 'Save role' }).click()
  await expect(row).toContainText('1')

  await row.getByRole('button', { name: /^Actions for/ }).click()
  await page.getByRole('menuitem', { name: 'Delete' }).click()
  await page.getByRole('alertdialog').getByRole('button', { name: 'Delete role' }).click()
  await expect(row).toHaveCount(0)
  await page.context().close()
})
