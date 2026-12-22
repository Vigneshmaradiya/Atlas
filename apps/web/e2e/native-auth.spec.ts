import { expect, test } from '@playwright/test'
import { addUser, chooseOwnPassword, loginAs, submitSignIn } from './auth.js'

// Atlas's own sign-in (ADR 0021).

test('the sign-in page is Atlas’s own, gives one generic error and is built for password managers', async ({ page }) => {
  await page.goto('/')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await expect(page).toHaveURL(/\/sign-in$/)
  await expect(page.getByLabel('Email')).toHaveAttribute('autocomplete', 'username')
  const password = page.getByLabel('Password', { exact: true })
  await expect(password).toHaveAttribute('autocomplete', 'current-password')
  await expect(password).toHaveAttribute('type', 'password')
  await page.getByRole('button', { name: 'Show password' }).click()
  await expect(password).toHaveAttribute('type', 'text')

  // Spaces cannot be typed or pasted into a password.
  await password.pressSequentially('ab cd')
  await expect(password).toHaveValue('abcd')
  await password.fill('')

  // Wrong password and unknown email read the same, and Enter submits.
  await page.getByLabel('Email').fill('alice@acme.test')
  await password.fill('not-the-right-one')
  await password.press('Enter')
  const alert = page.locator('p[role="alert"]')
  await expect(alert).toContainText('email or password is not right')
  const first = await alert.innerText()
  await page.getByLabel('Email').fill('nobody@nowhere.test')
  await password.press('Enter')
  await expect(alert).toHaveText(first)
  await expect(page.getByRole('button', { name: 'Sign in', exact: true })).toBeEnabled() // not stuck loading
})

test('forgot password answers the same for any address and points to the administrator', async ({ page }) => {
  await page.goto('/forgot-password')
  await page.getByLabel('Email').fill('someone.unknown@acme.test')
  await page.getByRole('button', { name: 'Get a reset link' }).click()
  await expect(page.getByRole('status')).toContainText('If that address has an account')
  await page.goto('/reset-password?token=nonsense')
  await page.getByLabel('New password', { exact: true }).fill('a-perfectly-fine-passphrase')
  await page.getByLabel('Confirm new password', { exact: true }).fill('a-perfectly-fine-passphrase')
  await page.getByRole('button', { name: 'Set password' }).click()
  await expect(page.locator('p[role="alert"]')).toContainText('not valid or has expired')
})

test('a new person chooses a password, manages sessions, and an administrator’s reset link works once', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  const email = `eve.${Date.now()}@acme.test`
  const temporary = await addUser(admin, 'Eve Example', email)

  // First sign-in with the temporary password forces a new one (the server refuses a session until then).
  const evCtx = await browser.newContext()
  const eve = await evCtx.newPage()
  await eve.goto('/')
  await eve.getByRole('button', { name: 'Sign in' }).click()
  await submitSignIn(eve, email, temporary)
  await expect(eve.getByRole('heading', { name: 'Choose your password' })).toBeVisible()
  await chooseOwnPassword(eve, 'first-chosen-passphrase')
  await expect(eve.getByRole('navigation', { name: 'Main' })).toBeVisible()

  // She stays signed in across a reload (silent refresh from the cookie), then reaches her sessions.
  await eve.reload()
  await eve.getByRole('button', { name: /Account menu/ }).click()
  await eve.getByRole('menuitem', { name: 'Profile' }).click()
  await expect(eve.getByRole('heading', { name: 'Your profile' })).toBeVisible()
  await expect(eve.getByText('This device')).toBeVisible()

  // Changing the password needs the current one.
  await eve.getByLabel('Current password').fill('wrong-current-password')
  await eve.getByLabel('New password', { exact: true }).fill('second-chosen-passphrase')
  await eve.getByLabel('Confirm new password').fill('second-chosen-passphrase')
  await eve.getByRole('button', { name: 'Change password' }).click()
  await expect(eve.locator('p[role="alert"]')).toContainText('current password is not right')
  await eve.getByLabel('Current password').fill('first-chosen-passphrase')
  await eve.getByRole('button', { name: 'Change password' }).click()
  await expect(eve.getByText('Password changed')).toBeVisible()

  // Sign out everywhere ends this session too, and a reload does not sign her back in.
  await eve.getByRole('button', { name: 'Sign out everywhere' }).first().click()
  await eve.getByRole('alertdialog').getByRole('button', { name: 'Sign out everywhere' }).click()
  await expect(eve.getByRole('button', { name: 'Sign in' })).toBeVisible()
  // Not reload(): signing out ends in window.location.assign('/'), which can still be in flight and makes reload() fail
  // with ERR_ABORTED. Wait for it to land, then load the page afresh.
  await eve.waitForURL((u) => u.pathname === '/')
  await eve.waitForLoadState('load')
  await eve.goto('/')
  await expect(eve.getByRole('button', { name: 'Sign in' })).toBeVisible()

  // The administrator copies a one-time reset link; it sets a password once and then is dead.
  await admin.getByRole('row', { name: new RegExp(email) }).getByRole('button', { name: /^Actions for/ }).click()
  await admin.getByRole('menuitem', { name: 'Copy reset link' }).click()
  const link = await admin.getByLabel('Reset link', { exact: true }).innerText()
  expect(link).toContain('/reset-password?token=')
  await admin.getByRole('button', { name: 'Done' }).click()

  await eve.goto(new URL(link).pathname + new URL(link).search)
  await eve.getByLabel('New password', { exact: true }).fill('third-chosen-passphrase')
  await eve.getByLabel('Confirm new password', { exact: true }).fill('third-chosen-passphrase')
  await eve.getByRole('button', { name: 'Set password' }).click()
  await expect(eve.getByRole('status')).toContainText('ready')
  await eve.goto(new URL(link).pathname + new URL(link).search)
  await eve.getByLabel('New password', { exact: true }).fill('fourth-chosen-passphrase')
  await eve.getByLabel('Confirm new password', { exact: true }).fill('fourth-chosen-passphrase')
  await eve.getByRole('button', { name: 'Set password' }).click()
  await expect(eve.locator('p[role="alert"]')).toContainText('not valid or has expired')

  await eve.goto('/sign-in')
  await submitSignIn(eve, email, 'third-chosen-passphrase')
  await expect(eve.getByRole('button', { name: /Account menu for Eve/ })).toBeVisible()

  await evCtx.close()
  await admin.context().close()
})
