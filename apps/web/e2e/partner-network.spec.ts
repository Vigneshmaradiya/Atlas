import { expect, test, type APIRequestContext, type Browser, type Page } from '@playwright/test'
import { pickCurrency } from './auth.js'

// Partner network (ADR 0026): two organisations that sign up on their own, connect, and exchange a purchase order, its
// confirmation, a ship notice and an invoice. Needs the API from scripts/e2e-isolated.sh (open sign-up).

const PASSWORD = 'a-long-passphrase-for-tests'
const run = Date.now().toString(36)

/** The setup wizard that follows sign-up: the first radio is the Trading pack (purchasing, sales, stock, accounts). */
async function finishWizard(page: Page, name: string) {
  await expect(page).toHaveURL(/\/setup$/)
  const wizard = page.getByRole('form', { name: 'Set up your organisation' })
  await wizard.getByLabel('Organisation name').fill(name)
  await wizard.getByLabel('Country (2 letters)').fill('GB')
  await pickCurrency(page, 'Currency', 'GBP', wizard)
  await wizard.getByRole('radio').first().check()
  await wizard.getByRole('button', { name: 'Set up my organisation' }).click()
  await expect(wizard).toHaveCount(0)
}

async function signUp(page: Page, name: string, email: string) {
  await page.getByLabel('Your name').fill('Ada Admin')
  await page.getByLabel('Email').fill(email)
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD)
  await page.getByRole('button', { name: 'Create organisation' }).click()
  await finishWizard(page, name)
}

/** A signed-in person's API calls, authorised like the web app (their own bearer token). */
async function api(request: APIRequestContext, email: string, password = PASSWORD, newPassword?: string) {
  const res = await request.post('/api/auth/login', { data: { email, password, new_password: newPassword } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  const call = async <T = any>(method: 'GET' | 'POST', path: string, data?: unknown): Promise<T> => {
    const r = await request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}` } })
    expect(r.ok(), `${method} ${path}: ${await r.text()}`).toBeTruthy()
    return (await r.json()) as T
  }
  return call
}

async function newContext(browser: Browser) {
  const context = await browser.newContext()
  await context.addInitScript(() => { localStorage.setItem('atlas.nav', JSON.stringify({ '*': true })); localStorage.setItem('atlas.space', 'all') })
  return { context, page: await context.newPage() }
}

test('a buyer invites a supplier, the supplier accepts, and an order is confirmed, shipped and invoiced across two organisations', async ({ browser }) => {
  test.setTimeout(240_000)
  const buyerName = `Buyer ${run} Ltd`
  const supplierName = `Supplier ${run} Ltd`
  const buyerEmail = `ada@buyer-${run}.test`
  const supplierEmail = `sales@supplier-${run}.test`

  // ---- The buyer organisation signs up and has a supplier, a product and an approved purchase order.
  const buyer = await newContext(browser)
  await buyer.page.goto('/signup')
  await buyer.page.getByLabel('Organisation name').fill(buyerName)
  await buyer.page.getByLabel('Address').fill(`buyer-${run}`)
  await signUp(buyer.page, buyerName, buyerEmail)
  const admin = await api(buyer.context.request, buyerEmail)
  // A second person approves (the creator cannot approve their own order).
  const roles = await admin<{ id: string; name: string }[]>('GET', '/roles')
  const created = await admin<{ temporary_password: string }>('POST', '/users', { email: `approver@buyer-${run}.test`, display_name: 'Ann Approver', role_ids: [roles.find((r) => r.name === 'approver')!.id] })
  const approver = await api((await browser.newContext()).request, `approver@buyer-${run}.test`, created.temporary_password, PASSWORD)
  const supplier = await admin<{ id: string }>('POST', '/suppliers', { code: 'STEEL', name: supplierName, email: supplierEmail })
  const unit = (await admin<{ id: string; code: string }[]>('GET', '/units')).find((u) => u.code === 'PCS')!
  const product = await admin<{ id: string }>('POST', '/products', { sku: 'BOLT-8', name: 'Bolt M8', unit_id: unit.id })
  const warehouse = (await admin<{ id: string }[]>('GET', '/warehouses'))[0]
  const po = await admin<{ id: string; number: string }>('POST', '/purchase-orders', {
    supplier_id: supplier.id, warehouse_id: warehouse.id, currency: 'GBP', lines: [{ product_id: product.id, quantity: '100', unit_price: '2.50' }],
  })
  await approver('POST', `/purchase-orders/${po.id}/approve`)

  // ---- The buyer invites the supplier from the supplier list. Not connected yet; then Invited, with a link to copy.
  await buyer.page.goto('/suppliers')
  const row = buyer.page.getByRole('row').filter({ hasText: supplierName })
  await expect(row).toContainText('Not connected')
  await row.getByRole('button', { name: 'Invite to Atlas' }).click()
  const dialog = buyer.page.getByRole('dialog')
  await expect(dialog.getByLabel('Contact email')).toHaveValue(supplierEmail)
  await dialog.getByRole('button', { name: 'Create invitation' }).click()
  const link = await dialog.getByLabel('Invitation link').inputValue()
  expect(link).toContain('/partner/accept?token=')
  await expect(dialog.getByRole('button', { name: 'Copy invitation link' })).toBeVisible()
  await dialog.getByRole('button', { name: 'Done' }).click()
  await expect(row).toContainText('Invited')

  // ---- A signed-out person opens the link: they see who invites, create their organisation (pre-filled), then accept.
  const sup = await newContext(browser)
  await sup.page.goto(new URL(link).pathname + new URL(link).search)
  await expect(sup.page.getByText(buyerName).first()).toBeVisible()
  await sup.page.getByRole('link', { name: 'Create your organisation' }).click()
  await expect(sup.page.getByLabel('Organisation name')).toHaveValue(supplierName)
  await expect(sup.page.getByLabel('Email')).toHaveValue(supplierEmail)
  await signUp(sup.page, supplierName, supplierEmail)
  await sup.page.goto('/')
  await sup.page.getByRole('link', { name: /Review it and accept/ }).click()
  await expect(sup.page.getByText(/will be connected to/)).toContainText(buyerName)
  await expect(sup.page.getByText(/They will see only what you send them/)).toBeVisible()
  await sup.page.getByRole('button', { name: `Accept as ${supplierName}` }).click()
  await expect(sup.page.getByText(/are now linked on Atlas/)).toBeVisible()
  // The buyer appears as a customer in the supplier's master data, and the link is used once.
  await sup.page.goto('/customers')
  await expect(sup.page.getByRole('row').filter({ hasText: buyerName })).toContainText(`Connected with ${buyerName}`)
  await sup.page.goto(new URL(link).pathname + new URL(link).search)
  await expect(sup.page.getByText(/not valid/)).toBeVisible()

  // ---- The buyer sees the connection and sends the purchase order.
  await buyer.page.goto('/suppliers')
  await expect(buyer.page.getByRole('row').filter({ hasText: supplierName })).toContainText(`Connected with ${supplierName}`)
  await buyer.page.goto('/partners')
  await expect(buyer.page.getByRole('row').filter({ hasText: supplierName })).toContainText('Connected')
  await buyer.page.goto(`/purchase-orders/${po.id}`)
  await buyer.page.getByRole('button', { name: 'Send to supplier' }).click()
  await expect(buyer.page.getByRole('list', { name: 'Supplier timeline' })).toContainText('Sent to the supplier')

  // ---- The supplier answers the incoming order.
  await sup.page.goto('/incoming-orders')
  await sup.page.getByRole('link', { name: po.number }).click()
  await expect(sup.page.getByText('Bolt M8')).toBeVisible()
  await sup.page.getByRole('button', { name: 'Confirm order' }).click()
  const confirm = sup.page.getByRole('dialog')
  await confirm.getByLabel('Quantity').fill('80')
  await confirm.getByLabel('Date').fill('2030-01-15')
  await confirm.getByRole('button', { name: 'Confirm order' }).click()
  await expect(sup.page.getByRole('button', { name: 'Send ship notice' })).toBeVisible()

  // ---- The buyer's purchase order now says Confirmed by supplier.
  await buyer.page.reload()
  await expect(buyer.page.getByText(/Confirmed by supplier on/)).toBeVisible()
  await expect(buyer.page.getByRole('list', { name: 'Supplier timeline' })).toContainText('line 1: 80')

  // ---- Ship notice, then invoice: the buyer gets a Shipped status and a DRAFT invoice.
  await sup.page.getByRole('button', { name: 'Send ship notice' }).click()
  await sup.page.getByRole('dialog').getByLabel('Carrier or tracking reference').fill('TRK-123')
  await sup.page.getByRole('dialog').getByRole('button', { name: 'Send ship notice' }).click()
  await expect(sup.page.getByRole('button', { name: 'Send ship notice' })).toHaveCount(0)
  await sup.page.getByRole('button', { name: 'Send invoice' }).click()
  await sup.page.getByRole('dialog').getByLabel('Invoice number').fill(`INV-${run}`)
  await sup.page.getByRole('dialog').getByRole('button', { name: 'Send invoice' }).click()
  await expect(sup.page.getByRole('button', { name: 'Send invoice' })).toHaveCount(0)
  await buyer.page.reload()
  const timeline = buyer.page.getByRole('list', { name: 'Supplier timeline' })
  await expect(timeline).toContainText('Shipped')
  await expect(timeline).toContainText('TRK-123')
  await expect(timeline).toContainText('Invoice received as a draft')
  await expect(buyer.page.getByRole('button', { name: 'Fill the receipt from the ship notice' })).toBeVisible()
  const invoices = await admin<{ items: { supplier_invoice_number: string; status: string }[] }>('GET', '/supplier-invoices')
  expect(invoices.items.find((i) => i.supplier_invoice_number === `INV-${run}`)?.status).toBe('draft')

  // ---- Revoking ends it for both: the supplier sees it ended and the buyer can no longer send.
  await buyer.page.goto('/partners')
  await buyer.page.getByRole('row').filter({ hasText: supplierName }).getByRole('button', { name: 'Revoke' }).click()
  await buyer.page.getByRole('alertdialog').getByRole('button', { name: 'Revoke connection' }).click()
  await expect(buyer.page.getByRole('row').filter({ hasText: supplierName })).toContainText('Not connected')
  await sup.page.goto('/partners')
  await expect(sup.page.getByRole('row').filter({ hasText: buyerName })).toContainText('Not connected')
  await buyer.context.close()
  await sup.context.close()
})
