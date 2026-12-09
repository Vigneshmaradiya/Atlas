import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('a saved view follows the person to a fresh browser and can be deleted', async ({ browser }) => {
  const name = `Without supplier ${Date.now()}`
  const first = await loginAs(browser, 'alice', 'alice-dev')
  await first.goto('/purchase-orders')
  await first.getByRole('button', { name: 'Columns' }).click()
  await first.getByRole('menuitemcheckbox', { name: 'Supplier' }).click()
  await first.keyboard.press('Escape')
  await expect(first.getByRole('columnheader', { name: 'Supplier' })).toHaveCount(0)
  await first.getByRole('button', { name: 'Views' }).click()
  await first.getByRole('menuitem', { name: 'Save current view' }).click()
  await first.getByLabel('View name').fill(name)
  await first.getByRole('dialog').getByRole('button', { name: 'Save' }).click()
  await expect(first.getByRole('dialog')).toHaveCount(0)

  // A new login is a new browser context: nothing in localStorage, so the view must come from the server.
  const second = await loginAs(browser, 'alice', 'alice-dev')
  await second.goto('/purchase-orders')
  await expect(second.getByRole('columnheader', { name: 'Supplier' })).toBeVisible()
  await second.getByRole('button', { name: 'Views' }).click()
  await second.getByRole('menuitem', { name, exact: true }).click()
  await expect(second.getByRole('columnheader', { name: 'Supplier' })).toHaveCount(0)

  // Views are private: another person does not see it.
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  await carol.goto('/purchase-orders')
  await carol.getByRole('button', { name: 'Views' }).click()
  await expect(carol.getByRole('menuitem', { name })).toHaveCount(0)

  await second.getByRole('button', { name: 'Views' }).click()
  await second.getByRole('menuitem', { name: `Delete ${name}` }).click()
  await second.getByRole('button', { name: 'Views' }).click()
  await expect(second.getByRole('menuitem', { name })).toHaveCount(0)
  await first.context().close()
  await second.context().close()
  await carol.context().close()
})
