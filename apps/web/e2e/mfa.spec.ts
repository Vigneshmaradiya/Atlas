import { createHmac } from 'node:crypto'
import { expect, test, type Page } from '@playwright/test'

// Two-step verification (ADR 0047): enrol on Security, sign out, sign in with an app code, then with a recovery code that
// works once. Needs the API from scripts/e2e-isolated.sh (open sign-up, ATLAS_SECRETS_KEY set).

const PASSWORD = 'a-long-passphrase-for-tests'

/** RFC 6238 (SHA-1, 6 digits, 30 s) for a base32 secret at a given step. */
function totp(secretB32: string, step: number): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  let bits = ''
  for (const ch of secretB32.replace(/=+$/, '').toUpperCase()) bits += alphabet.indexOf(ch).toString(2).padStart(5, '0')
  const key = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)))
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(step))
  const h = createHmac('sha1', key).update(counter).digest()
  const o = h[h.length - 1] & 0xf
  const n = ((h[o] & 0x7f) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3]
  return String(n % 1_000_000).padStart(6, '0')
}
const nowStep = () => Math.floor(Date.now() / 30_000)

async function signOut(page: Page) {
  await page.getByRole('button', { name: /Account menu/ }).click()
  await page.getByRole('menuitem', { name: 'Sign out' }).click()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()
}

async function passwordStep(page: Page, email: string) {
  await page.goto('/sign-in')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Sign in', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'Two-step verification' })).toBeVisible()
}

test('enrol two-step verification, then sign in with an app code and with a recovery code that works once', async ({ page }) => {
  const slug = `mfa${Date.now().toString(36)}`
  const email = `mia@${slug}.test`
  await page.goto('/signup')
  await page.getByLabel('Organisation name').fill(`Mfa ${slug} Ltd`)
  await page.getByLabel('Address').fill(slug)
  await page.getByLabel('Your name').fill('Mia Admin')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()
  await expect(page).toHaveURL(/\/setup$/)

  // Enrol: the key is shown once; a wrong code is refused without signing the person out.
  await page.goto('/account/security')
  await expect(page.getByRole('heading', { name: 'Two-step verification' })).toBeVisible()
  await page.getByRole('button', { name: 'Set up two-step verification' }).click()
  const secret = (await page.getByLabel('Setup key').innerText()).trim()
  expect(secret).toMatch(/^[A-Z2-7]{32}$/)
  await page.getByLabel('Code from the app').fill('000000')
  await page.getByRole('button', { name: 'Turn on' }).click()
  await expect(page.locator('p[role="alert"]')).toContainText('not right')
  await page.getByLabel('Code from the app').fill(totp(secret, nowStep()))
  await page.getByRole('button', { name: 'Turn on' }).click()
  const codes = page.getByRole('list', { name: 'Recovery codes' }).getByRole('listitem')
  await expect(codes).toHaveCount(10)
  const recovery = await codes.allInnerTexts()
  expect(new Set(recovery).size).toBe(10)
  await page.getByRole('button', { name: 'I have saved them' }).click()
  await expect(page.getByText('10 recovery codes left')).toBeVisible()
  // The secret is not on the page any more.
  await expect(page.getByText(secret)).toHaveCount(0)

  // Sign in with the app code. The code used to confirm is spent, so the next step's code is the fresh one (the server accepts one step ahead).
  await signOut(page)
  await passwordStep(page, email)
  await page.getByLabel('Verification code').fill('123456')
  await page.getByRole('button', { name: 'Verify and sign in' }).click()
  await expect(page.locator('p[role="alert"]')).toContainText('not right')
  await page.getByLabel('Verification code').fill(totp(secret, nowStep() + 1))
  await page.getByRole('button', { name: 'Verify and sign in' }).click()
  await expect(page.getByRole('button', { name: /Account menu/ })).toBeVisible()

  // Sign in with a recovery code: once.
  await signOut(page)
  await passwordStep(page, email)
  await page.getByLabel('Verification code').fill(recovery[0])
  await page.getByRole('button', { name: 'Verify and sign in' }).click()
  await expect(page.getByRole('button', { name: /Account menu/ })).toBeVisible()
  await page.goto('/account/security')
  await expect(page.getByText('9 recovery codes left')).toBeVisible()

  await signOut(page)
  await passwordStep(page, email)
  await page.getByLabel('Verification code').fill(recovery[0])
  await page.getByRole('button', { name: 'Verify and sign in' }).click()
  await expect(page.locator('p[role="alert"]')).toContainText('not right')
  await expect(page.getByRole('button', { name: /Account menu/ })).toHaveCount(0)
})
