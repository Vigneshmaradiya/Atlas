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
  await code.fill('X1')
  await expect(page.locator('#s-code-error')).toHaveCount(0)
  await page.context().close()
})
