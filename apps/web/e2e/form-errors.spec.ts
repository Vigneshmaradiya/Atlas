import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an empty required field is explained under the field, and typing clears it', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Suppliers' }).click()
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Email').fill('not-an-email')
  await page.getByRole('button', { name: 'Add supplier' }).last().click()
  const code = page.getByLabel('Code')
  await expect(code).toHaveAttribute('aria-invalid', 'true')
  await expect(code).toBeFocused()
  await expect(page.locator('#s-code-error')).toBeVisible()
  await expect(page.locator('#s-email-error')).toBeVisible()
  // Several errors are listed in one strip, and each name jumps to its field.
  const summary = page.getByRole('alert').filter({ hasText: 'fields need attention' })
  await expect(summary).toContainText('3 fields need attention')
  await summary.getByRole('button', { name: 'Email' }).click()
  await expect(page.getByLabel('Email')).toBeFocused()
  await code.fill('X1')
  await expect(page.locator('#s-code-error')).toHaveCount(0)
  await expect(summary).toContainText('2 fields need attention') // the strip follows the fields
  await page.context().close()
})

test('closing a form dialog with typed changes asks first; an untouched one closes at once', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Suppliers' }).click()
  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByRole('button', { name: 'Cancel' }).click() // nothing typed
  await expect(page.getByRole('dialog')).toHaveCount(0)

  await page.getByRole('button', { name: 'Add supplier' }).click()
  await page.getByLabel('Name', { exact: true }).fill('Half written')
  await page.keyboard.press('Escape')
  await expect(page.getByRole('alertdialog')).toContainText('Discard your changes?')
  await page.getByRole('button', { name: 'Keep editing' }).click()
  await expect(page.getByLabel('Name', { exact: true })).toHaveValue('Half written') // still there

  await page.getByRole('button', { name: 'Cancel' }).click()
  await page.getByRole('button', { name: 'Discard' }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.context().close()
})
