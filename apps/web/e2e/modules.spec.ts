import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Specs run in parallel against one organisation, so this never leaves a module switched off:
// it only tries the change the server must refuse.
test('an administrator sees the modules and the server protects dependencies', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Modules' }).click()
  await expect(page.getByRole('heading', { name: 'Modules' })).toBeVisible()
  await expect(page.getByText('Always on')).toHaveCount(2)
  // Planned business modules are listed but cannot be switched.
  await expect(page.getByRole('region', { name: 'Coming' }).getByText('Manufacturing')).toBeVisible()
  await expect(page.getByRole('button', { name: /Turn on Manufacturing/ })).toHaveCount(0)

  // Procurement needs inventory, so inventory cannot be turned off while procurement is on.
  await page.getByRole('button', { name: 'Turn off Inventory' }).click()
  await page.getByRole('alertdialog').getByRole('button', { name: 'Turn off' }).click()
  await expect(page.getByText(/turn off Procurement first/i)).toBeVisible()
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Stock' })).toBeVisible()
  await page.context().close()
})

test('someone without module.write has no Modules page', async ({ browser }) => {
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Modules' })).toHaveCount(0)
  await page.context().close()
})
