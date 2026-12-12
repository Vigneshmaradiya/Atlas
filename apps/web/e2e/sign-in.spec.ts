import { expect, test, type Page } from '@playwright/test'
import { addUser, chooseOwnPassword, loginAs, submitSignIn } from './auth.js'

const nav = (page: Page) => page.getByRole('navigation', { name: 'Main' })
async function signOut(page: Page) {
  await page.getByRole('button', { name: /Account menu/ }).click()
  await page.getByRole('menuitem', { name: 'Sign out' }).click()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible() // back on the front page
}

test('a password with spaces is kept exactly, "keep me signed in" is on, and Enter signs in from the field and from the Show button', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  const email = `spaces.${Date.now()}@acme.test`
  const temporary = await addUser(admin, 'Sam Spaces', email)
  const secret = '  two  spaces and a tail   ' // leading, double and trailing spaces are all part of the password

  const ctx = await browser.newContext()
  const page = await ctx.newPage()
  await page.goto('/sign-in')
  await submitSignIn(page, email, temporary)
  await chooseOwnPassword(page, secret)
  await expect(nav(page)).toBeVisible()
  // The session cookie outlives the browser: "keep me signed in" was on without being touched.
  expect((await ctx.cookies()).some((c) => c.expires > Date.now() / 1000 + 86_400)).toBe(true)
  await signOut(page)

  await page.goto('/sign-in')
  await expect(page.getByRole('checkbox', { name: 'Keep me signed in' })).toBeChecked()
  const password = page.getByLabel('Password', { exact: true })
  await page.getByLabel('Email').fill(email)
  await password.fill(secret)
  await page.getByRole('button', { name: 'Show password' }).click()
  await expect(password).toHaveValue(secret) // nothing was trimmed or changed by showing it
  await expect(password).toBeFocused()
  await page.getByRole('button', { name: 'Hide password' }).focus()
  await page.keyboard.press('Enter') // Enter on the toggle submits; it does not just flip it
  await expect(nav(page)).toBeVisible()
  await signOut(page)

  // The same words without the outer spaces are a different password.
  await page.goto('/sign-in')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(secret.trim())
  await page.getByLabel('Password', { exact: true }).press('Enter')
  await expect(page.locator('p[role="alert"]')).toContainText('not right')
  await page.getByLabel('Password', { exact: true }).fill(secret)
  await page.getByLabel('Password', { exact: true }).press('Enter') // Enter in the field
  await expect(nav(page)).toBeVisible()
  await ctx.close()
  await admin.context().close()
})

test('a request refused with 401 renews the access token once and goes through; a 401 about anything else signs no one out', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  let refused = 0
  const answers: number[] = []
  page.on('response', (r) => { if (r.url().includes('/api/users?')) answers.push(r.status()) })
  await page.route('**/api/users*', async (route) => {
    if (refused++ === 0) await route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'token expired' } } })
    else await route.continue()
  })
  const renewed = page.waitForRequest((r) => r.url().endsWith('/api/auth/refresh'))
  await nav(page).getByRole('link', { name: 'Users' }).click()
  await renewed
  await expect(page.getByRole('button', { name: 'Add user' })).toBeVisible() // the repeated call succeeded
  await expect.poll(() => answers).toEqual([401, 200]) // refused once, renewed, repeated once

  // A 401 that is not about the token (the renewal itself works) must not end the session.
  await page.route('**/api/roles*', (route) => route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'not for you' } } }))
  const calls = { refresh: 0, roles: 0 }
  page.on('request', (r) => { if (r.url().endsWith('/api/auth/refresh')) calls.refresh++; if (r.url().includes('/api/roles')) calls.roles++ })
  await nav(page).getByRole('link', { name: 'Roles' }).click()
  await page.waitForTimeout(3000)
  expect(calls.refresh).toBeLessThanOrEqual(2) // renewed once for the refused call, never in a loop
  expect(calls.roles).toBeLessThanOrEqual(4)
  await expect(nav(page)).toBeVisible()
  await page.reload() // and the session is still there after a reload
  await expect(nav(page)).toBeVisible()
  await page.context().close()
})
