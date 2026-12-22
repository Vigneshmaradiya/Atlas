import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// Finance specs share the chart, the fiscal period and the account mapping, so they run one after another in one worker.
test.describe.configure({ mode: 'serial' })

// Written but not yet run against the dev stack (ADR 0013: the foundation slice has had no accounting review).
test('a journal entry is drafted by one person, posted by another, then reversed', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const memo = `e2e ${Date.now()}`
  const today = new Date().toISOString().slice(0, 10)

  // Accounts: the starter chart, if the company has none yet.
  await alice.goto('/accounts')
  await expect(alice.getByRole('heading', { name: 'Accounts' })).toBeVisible()
  const starter = alice.getByRole('button', { name: 'Add starter chart' })
  if (await starter.isVisible().catch(() => false)) await starter.click()
  await expect(alice.getByRole('cell', { name: '1100', exact: true })).toBeVisible()

  // A period covering today, unless one exists.
  await alice.goto('/fiscal-periods')
  await alice.waitForLoadState('networkidle') // the list must have loaded before we decide a period is missing
  if ((await alice.getByRole('row').filter({ hasText: 'Open' }).count()) === 0) {
    await alice.getByRole('button', { name: 'New period' }).click()
    const d = alice.getByRole('dialog')
    await d.getByLabel('Name').fill(`e2e-${Date.now()}`)
    await d.getByLabel('From').fill(`${today.slice(0, 4)}-01-01`)
    await d.getByLabel('To').fill(`${today.slice(0, 4)}-12-31`)
    await d.getByRole('button', { name: 'Add period' }).click()
    await expect(d).toHaveCount(0)
  }

  // Alice drafts a balanced entry; an unbalanced one cannot be saved.
  await alice.goto('/journal-entries/new')
  await alice.getByLabel('Memo').fill(memo)
  await alice.getByLabel('Debit 1').fill('25')
  await alice.getByLabel('Credit 2').fill('20')
  await expect(alice.getByText('Not balanced yet.')).toBeVisible()
  await expect(alice.getByRole('button', { name: 'Save draft' })).toBeDisabled()
  await alice.getByLabel('Credit 2').fill('25')
  await expect(alice.getByText('Balanced.')).toBeVisible()
  await alice.getByRole('button', { name: 'Save draft' }).click()
  // A draft holds a placeholder; the legal number is taken when it is posted (ADR 0029).
  await expect(alice.getByRole('heading', { name: /DRAFT-\w+/ })).toBeVisible()
  await expect(alice.getByText('Draft', { exact: true })).toBeVisible()

  // Segregation: the creator is refused, a second person posts.
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText(/cannot post it/i)).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()

  // Trial balance shows the posted amounts.
  await carol.goto('/trial-balance')
  await expect(carol.getByRole('cell', { name: '1100', exact: true })).toBeVisible()

  // Reversal: a linked draft, posted by someone other than its creator.
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Reverse' }).click()
  await expect(carol.getByText('Reverses')).toBeVisible()
  await alice.goto(carol.url())
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText('Posted').first()).toBeVisible()
})

test('a supplier invoice is entered by one person, matched, posted by another, then paid in part', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')
  const stamp = Date.now()
  const number = `E2E-${stamp}`
  const today = new Date().toISOString().slice(0, 10)

  // Setup: the starter chart, if the company has none yet.
  await alice.goto('/accounts')
  // Wait for the list to settle first: either accounts exist or the empty state shows.
  await expect(alice.getByText('No accounts yet').or(alice.getByRole('cell', { name: '2100', exact: true }))).toBeVisible()
  if (await alice.getByText('No accounts yet').isVisible()) {
    const done = alice.waitForResponse((r) => r.url().includes('/accounts/template'))
    await alice.getByRole('button', { name: 'Add starter chart' }).click()
    await done
    // A parallel spec may have added it a moment earlier; reloading shows the truth either way.
    await alice.reload()
  }
  await expect(alice.getByRole('cell', { name: '2100', exact: true })).toBeVisible()

  // Setup: a period covering today, unless an open one exists.
  await alice.goto('/fiscal-periods')
  await expect(alice.getByRole('heading', { name: 'Fiscal periods' })).toBeVisible()
  await alice.waitForLoadState('networkidle') // the list must have loaded before we decide a period is missing
  if ((await alice.getByRole('row').filter({ hasText: 'Open' }).count()) === 0) {
    await alice.getByRole('button', { name: 'New period' }).click()
    const d = alice.getByRole('dialog')
    await d.getByLabel('Name').fill(`e2e-${stamp}`)
    await d.getByLabel('From').fill(`${today.slice(0, 4)}-01-01`)
    await d.getByLabel('To').fill(`${today.slice(0, 4)}-12-31`)
    await d.getByRole('button', { name: 'Add period' }).click()
    await expect(d).toHaveCount(0)
  }

  // Setup: the account mapping, through the settings page.
  await alice.goto('/finance-settings')
  await expect(alice.getByRole('heading', { name: 'Finance settings' })).toBeVisible()
  for (const [label, code] of [['Payable account', '2100'], ['GRNI account', '2100'], ['Purchase expense account', '5100'], ['Bank account', '1100']]) {
    await expect(alice.getByRole('listbox')).toHaveCount(0)
    await alice.getByRole('combobox', { name: label }).click()
    await alice.getByRole('option', { name: new RegExp(`^${code}`) }).click()
  }
  await alice.getByRole('button', { name: 'Save settings' }).click()
  await expect(alice.getByText(/Finance settings saved/)).toBeVisible()

  // Setup: a purchase order, created by alice, approved and received in full by carol.
  await alice.goto('/purchase-orders/new')
  await alice.getByLabel('Notes').fill(`ap ${stamp}`)
  await alice.getByLabel('Quantity 1').fill('5')
  await alice.getByLabel('Unit price 1').fill('1')
  await alice.getByRole('button', { name: 'Create draft' }).click()
  await expect(alice.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  const po = (await alice.getByRole('heading', { level: 1 }).innerText()).match(/PO-\d+/)![0]
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Approve' }).click()
  await expect(carol.getByRole('heading', { name: /approved/i })).toBeVisible()
  await carol.getByLabel('Receive quantity 1').fill('5')
  await carol.getByRole('button', { name: 'Receive' }).click()
  await expect(carol.getByRole('heading', { name: /received/i })).toBeVisible()

  // Alice enters a draft invoice against that order.
  await alice.goto('/supplier-invoices/new')
  await alice.getByRole('combobox', { name: 'Purchase order' }).click()
  await alice.getByRole('option', { name: new RegExp(po) }).click()
  await alice.getByLabel('Supplier invoice number').fill(number)
  await alice.getByLabel(/Quantity line 1/).fill('5')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /DRAFT-\w+/ })).toBeVisible()
  await expect(alice.getByText('Draft').first()).toBeVisible()
  await expect(alice.getByText(/Three-way match/).first()).toBeVisible()

  // Segregation: the person who entered it cannot post it; a second person does.
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText(/cannot post/i).first()).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Posted').first()).toBeVisible()
  await expect(carol.getByRole('link', { name: 'posting entry' })).toBeVisible()
  const invoice = (await carol.getByRole('heading', { level: 1 }).innerText()).match(/SI-[\w.-]+/)![0]

  // A partial payment: entered by alice, posted by carol; the invoice keeps an open balance.
  await alice.goto('/supplier-payments')
  await alice.getByLabel(`Amount for ${invoice}`).fill('0.01')
  await alice.getByLabel('Reference').fill(`ref-${stamp}`)
  await alice.getByRole('button', { name: 'Save draft payment' }).click()
  await carol.goto('/supplier-payments')
  const row = carol.getByRole('row').filter({ hasText: `ref-${stamp}` })
  await row.getByRole('button', { name: /Post payment DRAFT-/ }).click()
  await expect(row.getByText('Posted')).toBeVisible()

  // The aging report lists the open invoice.
  await carol.goto('/payables-aging')
  await expect(carol.getByRole('heading', { name: 'Payables aging' })).toBeVisible()
  await expect(carol.getByRole('cell', { name: number })).toBeVisible()

  await alice.context().close()
  await carol.context().close()
})

// Needs a delivered sales order (sales.spec.ts, with stock from the procurement specs); skips itself when there is none.
// It lives here so it never races the other tests that save the finance settings.
test('a delivered order is invoiced in part, posted by another person, and collected in part', async ({ browser }) => {
  const alice = await loginAs(browser, 'alice', 'alice-dev')
  const carol = await loginAs(browser, 'carol', 'carol-dev')

  // Chart and open period (finance.spec.ts does the same; whichever runs first creates them).
  await alice.goto('/accounts')
  const starter = alice.getByRole('button', { name: 'Add starter chart' })
  await expect(starter.or(alice.getByRole('cell', { name: '1100', exact: true }))).toBeVisible()
  if (await starter.isVisible()) await starter.click()
  await expect(alice.getByRole('cell', { name: '1100', exact: true })).toBeVisible()
  const today = new Date().toISOString().slice(0, 10)
  await alice.goto('/fiscal-periods')
  await expect(alice.getByRole('heading', { name: 'Fiscal periods' }).or(alice.getByRole('heading', { name: 'Periods' }))).toBeVisible()
  if ((await alice.getByRole('row').filter({ hasText: 'Open' }).count()) === 0) {
    await alice.getByRole('button', { name: 'New period' }).click()
    const d = alice.getByRole('dialog')
    await d.getByLabel('Name').fill(`e2e-ar-${Date.now()}`)
    await d.getByLabel('From').fill(`${today.slice(0, 4)}-01-01`)
    await d.getByLabel('To').fill(`${today.slice(0, 4)}-12-31`)
    await d.getByRole('button', { name: 'Add period' }).click()
    // A parallel spec may have created the period first; then the dialog stays open with an overlap error.
    await d.waitFor({ state: 'hidden', timeout: 4000 }).catch(() => alice.keyboard.press('Escape'))
  }

  // Account mapping for receivables (the first account of each kind in the starter chart).
  await alice.goto('/finance-settings')
  for (const [label, code] of [['Receivable account', '1200'], ['Revenue account', '4100'], ['Bank account', '1100']] as const) {
    await alice.getByRole('combobox', { name: label }).click()
    await alice.getByRole('option', { name: new RegExp(`^${code}`) }).click()
  }
  await alice.getByRole('button', { name: 'Save settings' }).click()
  await expect(alice.getByText('Finance settings saved')).toBeVisible()

  // An order with something delivered.
  await alice.goto('/sales-orders')
  const row = alice.getByRole('row').filter({ hasText: /delivered/i }).first()
  test.skip((await row.count()) === 0, 'no delivered sales order: needs stock from the procurement specs')
  await row.getByRole('link').first().click()
  await expect(alice.getByRole('heading', { name: /SO-\d+/ })).toBeVisible()
  await expect(alice.getByText('Related documents')).toBeVisible()

  // Create invoice from the order: the form is prefilled; invoice only part of the first line.
  await alice.getByRole('link', { name: 'Create invoice' }).click()
  await expect(alice.getByRole('heading', { name: 'New customer invoice' })).toBeVisible()
  const qty = alice.getByRole('textbox', { name: /^Quantity / }).first()
  await expect(qty).not.toHaveValue('')
  await qty.fill('1')
  await alice.getByRole('button', { name: 'Save draft' }).click()
  await expect(alice.getByRole('heading', { name: /DRAFT-\w+/ })).toBeVisible()
  await expect(alice.getByText('Related documents')).toBeVisible()

  // Segregation: the person who entered it is refused, a second person posts.
  await alice.getByRole('button', { name: 'Post' }).click()
  await expect(alice.getByText(/cannot post it/i)).toBeVisible()
  await carol.goto(alice.url())
  await carol.getByRole('button', { name: 'Post' }).click()
  await expect(carol.getByText('Unpaid').first()).toBeVisible()

  // Receipts: collecting more than is open is refused; a smaller amount is a draft that alice posts.
  await alice.goto('/customer-receipts')
  await alice.getByRole('textbox', { name: /^Amount for CI-/ }).first().fill('999999999')
  await alice.getByRole('button', { name: 'Save draft receipt' }).click()
  await expect(alice.getByRole('alert')).toContainText(/exceeds/i)
  await alice.getByRole('textbox', { name: /^Amount for CI-/ }).first().fill('0.01')
  await alice.getByRole('button', { name: 'Save draft receipt' }).click()
  await carol.goto('/customer-receipts')
  await carol.getByRole('button', { name: /^Post receipt DRAFT-/ }).first().click()
  await expect(carol.getByRole('row').filter({ hasText: 'Posted' }).first()).toBeVisible()

  // Reports.
  await carol.goto('/receivables-aging')
  await expect(carol.getByRole('heading', { name: 'Receivables aging' })).toBeVisible()
  await carol.goto('/customer-statement')
  await expect(carol.getByRole('heading', { name: 'Customer statement' })).toBeVisible()
})
