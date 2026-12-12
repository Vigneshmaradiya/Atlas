import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// The app shell must fill the window at any size, and scrolling the sidebar must not move the page or the main area.
for (const [width, height] of [[1440, 1000], [2576, 1400], [1024, 700]]) {
  test(`the shell fills a ${width}x${height} window and the sidebar scrolls on its own`, async ({ browser }) => {
    const page = await loginAs(browser, 'alice', 'alice-dev') // every menu section is open, so the sidebar is long
    await page.setViewportSize({ width, height })
    // Make the main area longer than the window too.
    await page.locator('main#main > div').evaluate((el) => { const s = document.createElement('div'); s.style.height = '4000px'; el.append(s) })
    const metrics = () => page.evaluate(() => {
      const box = (q: string) => document.querySelector(q)!.getBoundingClientRect()
      return {
        inner: innerHeight, docScroll: document.documentElement.scrollHeight, pageY: scrollY, main: box('main#main').bottom,
        navTop: document.querySelector('nav[aria-label="Main"]')!.scrollTop, mainTop: document.querySelector('main#main')!.scrollTop,
      }
    })
    const before = await metrics()
    expect(before.main).toBe(before.inner)
    expect(before.docScroll).toBeLessThanOrEqual(before.inner)
    await page.mouse.move(60, height / 2) // over the sidebar
    for (let i = 0; i < 8; i++) await page.mouse.wheel(0, 600)
    await expect.poll(async () => (await metrics()).navTop).toBeGreaterThan(0)
    const after = await metrics()
    expect(after.mainTop).toBe(0) // the sidebar's scrolling did not chain into the main area
    expect(after.pageY).toBe(0) // nor into the page
    expect(after.main).toBe(after.inner)
    await page.mouse.move(width - 100, height / 2) // over the main area
    for (let i = 0; i < 4; i++) await page.mouse.wheel(0, 600)
    await expect.poll(async () => (await metrics()).mainTop).toBeGreaterThan(0)
    const end = await metrics()
    expect(end.navTop).toBe(after.navTop)
    expect(end.pageY).toBe(0)
    await page.context().close()
  })
}
