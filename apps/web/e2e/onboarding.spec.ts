import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

test('an administrator sees the setup checklist and invites a person, who accepts the link and signs in', async ({ browser }) => {
  const admin = await loginAs(browser, 'carol', 'carol-dev')
  const nav = admin.getByRole('navigation', { name: 'Main' })

  // The checklist is computed from real data; the seeded organisation already has a company.
  await nav.getByRole('link', { name: 'Setup' }).click()
  await expect(admin.getByRole('heading', { name: 'Setup' })).toBeVisible()
  await expect(admin.getByRole('region', { name: 'Setup checklist' }).getByText('Create your company')).toBeVisible()
  await expect(admin.getByRole('form', { name: 'Set up your organisation' })).toHaveCount(0) // not a new organisation

  await nav.getByRole('link', { name: 'Invitations' }).click()
  const email = `nina.${Date.now()}@acme.test`
  await admin.getByLabel('Email').fill(email)
  await admin.getByLabel('Role').selectOption({ label: 'viewer' })
  await admin.getByRole('button', { name: 'Create invitation' }).click()
  const link = await admin.locator('code[aria-label="Invitation link"]').innerText()
  expect(link).toContain('/accept-invite?token=')
  await admin.getByRole('button', { name: 'Done' }).click()
  await expect(admin.getByRole('listitem').filter({ hasText: email })).toContainText('pending')

  // The same email cannot be invited twice while one is open.
  await admin.getByLabel('Email').fill(email)
  await admin.getByLabel('Role').selectOption({ label: 'viewer' })
  await admin.getByRole('button', { name: 'Create invitation' }).click()
  await expect(admin.getByText(/open invitation/)).toBeVisible()

  // The invitee opens the link without being signed in and gets a one-time password.
  const nina = await browser.newContext().then((c) => c.newPage())
  await nina.goto(new URL(link).pathname + new URL(link).search)
  await expect(nina.getByText(email)).toBeVisible()
  await nina.getByLabel('Your full name').fill('Nina New')
  await nina.getByRole('button', { name: 'Create my account' }).click()
  const password = await nina.getByLabel('Temporary password', { exact: true }).innerText()
  expect(password.length).toBeGreaterThan(20)

  // The link works once only.
  await nina.reload()
  await expect(nina.getByText(/not valid/)).toBeVisible()
})
