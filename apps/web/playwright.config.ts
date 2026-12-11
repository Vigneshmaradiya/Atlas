import { defineConfig } from '@playwright/test'

// Runs against the local dev stack: `docker compose up -d`, the API on :3000 (with the dev seed
// loaded) and `npm run dev` on :5173. Uses the installed Google Chrome, so no browser download.
export default defineConfig({
  testDir: './e2e',
  timeout: 60_000,
  fullyParallel: false,
  retries: 0,
  reporter: [['list']],
  use: {
    baseURL: process.env.E2E_BASE_URL ?? 'http://localhost:5173',
    channel: 'chrome',
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  // Posting rules are company-wide and change what every stock movement needs (an open period), so the spec that
  // switches them on runs after everything else. The tax spec changes the tenant-wide rounding mode, so it runs there too.
  projects: [
    { name: 'main', testIgnore: /(stock-valuation|tax)\.spec/ },
    { name: 'posting', testMatch: /(stock-valuation|tax)\.spec/, dependencies: ['main'] },
  ],
  outputDir: 'test-results',
})
