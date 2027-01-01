import { createHmac } from 'node:crypto'
import { expect, test } from '@playwright/test'

// Regression test (ADR 0047): at 390 px wide each recovery code
// (xxxx-xxxx-xxxx-xxxx) wraps over two lines inside the two-column grid, so the person cannot tell which halves belong together
// when copying the codes by hand. Run: scripts/e2e-isolated.sh e2e/mfa-layout.spec.ts

const PASSWORD = 'a-long-passphrase-for-tests'
function totp(secretB32: string, step: number): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  let bits = ''
  for (const ch of secretB32) bits += alphabet.indexOf(ch).toString(2).padStart(5, '0')
  const key = Buffer.from(bits.match(/.{8}/g)!.map((b) => parseInt(b, 2)))
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(step))
  const h = createHmac('sha1', key).update(counter).digest()
  const o = h[h.length - 1] & 0xf
  const n = ((h[o] & 0x7f) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3]
  return String(n % 1_000_000).padStart(6, '0')
}

test('each recovery code stays on one line at 390 px wide', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const slug = `mfb${Date.now().toString(36)}`
  await page.goto('/signup')
  await page.getByLabel('Organisation name').fill(`Mfb ${slug} Ltd`)
  await page.getByLabel('Address').fill(slug)
  await page.getByLabel('Your name').fill('Mia Admin')
  await page.getByLabel('Email').fill(`mia@${slug}.test`)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()
  await expect(page).toHaveURL(/\/setup$/)
  await page.goto('/account/security')
  await page.getByRole('button', { name: 'Set up two-step verification' }).click()
  const secret = (await page.getByLabel('Setup key').innerText()).trim()
  await page.getByLabel('Code from the app').fill(totp(secret, Math.floor(Date.now() / 30_000)))
  await page.getByRole('button', { name: 'Turn on' }).click()
  const items = page.getByRole('list', { name: 'Recovery codes' }).getByRole('listitem')
  await expect(items).toHaveCount(10)
  for (let i = 0; i < 10; i++) {
    const { height, lineHeight } = await items.nth(i).evaluate((el) => {
      const cs = getComputedStyle(el)
      return { height: el.getBoundingClientRect().height, lineHeight: parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.2 }
    })
    expect(height, `recovery code ${i + 1} wraps onto a second line`).toBeLessThan(lineHeight * 1.5)
  }
})
