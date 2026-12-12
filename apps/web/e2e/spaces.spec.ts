import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'
import { APPS, SPACES, accessFor } from '../src/shell/spaces'

// The built-in roles of database/migrations/0051 (atlas_seed_standard_roles): '@read' is every *.read permission.
const READ = [...new Set(APPS.map((a) => a.item.permission).filter((p): p is string => !!p && p.endsWith('.read')))]
const WORK = SPACES.flatMap((s) => s.works)
const ROLES: Record<string, string[]> = {
  admin: [...READ, ...WORK, ...APPS.map((a) => a.item.permission ?? '')],
  buyer: [...READ, 'purchase_order.write', 'supplier.write', 'product.write', 'requisition.write', 'report.write', 'partner.write', 'partner_message.send'],
  storekeeper: [...READ, 'goods_receipt.write', 'goods_receipt.reverse', 'reorder_level.write', 'warehouse.write', 'stock.transfer', 'stock.count', 'stock.reserve', 'stock.issue', 'delivery.write', 'report.write'],
  accountant: [...READ, 'account.write', 'journal.write', 'journal.post', 'period.close', 'supplier_invoice.write', 'supplier_invoice.post', 'payment.write', 'payment.post',
    'cost_centre.write', 'budget.write', 'customer_invoice.write', 'customer_invoice.post', 'receipt.write', 'receipt.post', 'posting_rule.write', 'report.write', 'tax_code.write'],
  sales_clerk: [...READ, 'customer.write', 'quotation.write', 'sales_order.write', 'sales_order.confirm', 'delivery.write', 'customer_invoice.write', 'report.write', 'partner.write', 'partner_message.send'],
  viewer: READ,
}
const spacesOf = (role: string, modules?: string[]) => {
  const held = new Set(ROLES[role])
  return accessFor((p) => held.has(p), (m) => !modules || modules.includes(m)).spaces
}

test('spaces follow what a role does, not what it may read', () => {
  expect(spacesOf('buyer')).toEqual(['buying', 'reports'])
  expect(spacesOf('storekeeper')).toEqual(['warehouse', 'reports'])
  expect(spacesOf('accountant')).toEqual(['accounting', 'controlling', 'reports'])
  expect(spacesOf('sales_clerk')).toEqual(['selling', 'reports'])
  expect(spacesOf('admin')).toEqual(SPACES.map((s) => s.id))
  // Someone who only reads has no work anywhere, so every space they can read shows.
  expect(spacesOf('viewer').length).toBeGreaterThan(3)
})

test('a switched-off module and a missing permission are both explained', () => {
  const held = new Set(ROLES.buyer.filter((p) => p !== 'finance.read'))
  const a = accessFor((p) => held.has(p), (m) => m !== 'inventory')
  expect(a.hidden.find((h) => h.app.item.to === '/stock')).toMatchObject({ why: 'module' })
  expect(a.hidden.find((h) => h.app.item.to === '/journal-entries')).toMatchObject({ why: 'permission', code: 'finance.read' })
})

test('the shell opens in a space, shows only its sections, and remembers the choice', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev', { spaces: true })
  const nav = page.getByRole('navigation', { name: 'Main' })
  // Alice is an administrator: several spaces, so Home is the Overview with a tile per space.
  await expect(page.getByRole('region', { name: 'Spaces' })).toBeVisible()
  await page.getByRole('combobox', { name: 'Space' }).click()
  await page.getByRole('option', { name: 'Buying' }).click()
  await expect(page.getByRole('heading', { name: 'Buying', level: 1 })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Journal entries' })).toHaveCount(0)
  await expect(nav.getByRole('link', { name: 'Sales orders' })).toHaveCount(0)

  // Opening a page of another space moves there; the choice survives a reload.
  await nav.getByRole('link', { name: 'Home' }).click()
  await page.getByRole('combobox', { name: 'Space' }).click()
  await page.getByRole('option', { name: 'Accounting' }).click()
  await expect(nav.getByRole('link', { name: 'Journal entries' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Purchase orders' })).toHaveCount(0)
  await page.reload()
  await expect(page.getByRole('combobox', { name: 'Space' })).toContainText('Accounting')

  await nav.getByRole('button', { name: 'All apps' }).click()
  await expect(nav.getByRole('link', { name: 'Purchase orders' })).toBeVisible()
  await expect(nav.getByRole('link', { name: 'Journal entries' })).toBeVisible()
  await page.context().close()
})

test('Roles explains what a role sees and Users explains why an app is missing', async ({ browser }) => {
  const page = await loginAs(browser, 'alice', 'alice-dev')
  await page.goto('/roles')
  const panel = page.getByRole('region', { name: 'What this role sees' })
  await panel.getByLabel('Role').selectOption({ label: 'buyer' })
  await expect(panel.getByRole('region', { name: 'Spaces' }).getByText('Buying')).toBeVisible()
  await expect(panel.getByRole('region', { name: 'Spaces' }).getByText('Accounting')).toHaveCount(0)

  await page.goto('/users')
  await page.getByRole('button', { name: /View effective access for/ }).first().click()
  await expect(page.getByRole('dialog').getByRole('region', { name: 'Spaces' })).toBeVisible()
  await page.context().close()
})
