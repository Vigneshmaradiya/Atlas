import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// After the identity provider restarts, the browser can hold a session the API rejects. It must clear it, not hang.
test('a session the API rejects is cleared and the visitor sees the sign-in screen', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  // A session ends when /auth/refresh says so (a 401 from any other call does not end it, see sign-in.spec.ts).
  await page.route('**/api/auth/refresh', (route) => route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'session ended' } } }))
  await page.reload()
  await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()
  await page.context().close()
})
