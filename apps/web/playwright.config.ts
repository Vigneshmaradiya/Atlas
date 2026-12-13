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
    // Magic UI animations stop for visitors who ask for less motion; tests never wait on them.
    reducedMotion: 'reduce',
  },
  // Posting rules are company-wide and change what every stock movement needs (an open period), so the spec that
  // switches them on runs after everything else. The tax spec changes the tenant-wide rounding mode, so it runs there too.
  // The workflow specs activate an approval workflow for the whole organisation. Its first step needs the Approver role,
  // which no seeded user holds, so while one is active any other spec that approves a purchase order is refused
  // (this made stock-transfers fail about one run in four). They run last, on their own.
  projects: [
    { name: 'main', testIgnore: /(stock-valuation|tax|workflows)\.spec/ },
    { name: 'posting', testMatch: /(stock-valuation|tax)\.spec/, dependencies: ['main'] },
    { name: 'tenant-config', testMatch: /workflows\.spec/, dependencies: ['posting'] },
  ],
  outputDir: 'test-results',
})
