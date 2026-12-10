import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator adds a person, who signs in with the temporary password and sees only what the role allows', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  await admin.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Users' }).click()
  await expect(admin.getByRole('heading', { name: 'Users' })).toBeVisible()

  const email = `dana.${Date.now()}@acme.test`
  await admin.getByRole('button', { name: 'Add user' }).click()
  await admin.getByLabel('Full name').fill('Dana Doe')
  await admin.getByLabel('Email').fill(email)
  await admin.getByRole('checkbox', { name: 'viewer' }).check() // a role: read-only access
  await admin.getByRole('button', { name: 'Create user' }).click()
  const password = await admin.getByLabel('Temporary password', { exact: true }).innerText()
  expect(password.length).toBeGreaterThan(20)
  await admin.getByRole('button', { name: 'Done' }).click()
  await expect(admin.getByRole('row', { name: new RegExp(email) })).toContainText(/viewer/i)

  // The same email cannot be added twice.
  await admin.getByRole('button', { name: 'Add user' }).click()
  await admin.getByLabel('Full name').fill('Dana Again')
  await admin.getByLabel('Email').fill(email)
  await admin.getByRole('checkbox', { name: 'viewer' }).check()
  await admin.getByRole('button', { name: 'Create user' }).click()
  await expect(admin.getByRole('alert')).toContainText('already exists')
  await admin.getByRole('button', { name: 'Cancel' }).click()

  // Dana signs in with the temporary password and must choose her own.
  const danaContext = await browser.newContext()
  await danaContext.addInitScript(() => localStorage.setItem('atlas.nav', JSON.stringify({ '*': true })))
  const dana = await danaContext.newPage()
  await dana.goto('/')
  await dana.getByRole('button', { name: 'Sign in' }).click()
  await dana.getByLabel('Username or email').fill(email)
  await dana.getByLabel('Password', { exact: true }).fill(password)
  await dana.getByRole('button', { name: 'Sign In' }).click()
  await dana.getByLabel('New Password', { exact: true }).fill('Dana-new-pass-1!')
  await dana.getByLabel('Confirm password').fill('Dana-new-pass-1!')
  await dana.getByRole('button', { name: 'Submit' }).click()
  await expect(dana.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  await expect(dana.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Users' })).toHaveCount(0) // a viewer cannot manage people
  await dana.getByRole('button', { name: /Account menu/ }).click()
  await expect(dana.getByRole('menu').getByText('viewer')).toBeVisible()

  // Deactivating ends access at once.
  await admin.getByRole('row', { name: new RegExp(email) }).getByRole('button', { name: /^Actions for/ }).click()
  await admin.getByRole('menuitem', { name: 'Deactivate' }).click()
  await admin.getByRole('alertdialog').getByRole('button', { name: 'Deactivate' }).click()
  await expect(admin.getByRole('row', { name: new RegExp(email) })).toContainText('Deactivated')
  await dana.reload()
  await expect(dana.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' })).toHaveCount(0)

  await dana.context().close()
  await admin.context().close()
})

test('a person without user permissions has no Users page', async ({ browser }) => {
  const page = await loginAs(browser, 'bob', 'bob-dev')
  await expect(page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Users' })).toHaveCount(0)
  await page.context().close()
})
