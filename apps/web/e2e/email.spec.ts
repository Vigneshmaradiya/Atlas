import { spawn, type ChildProcess } from 'node:child_process'
import net from 'node:net'
import { expect, test } from '@playwright/test'
import { loginAs } from './auth.js'

// A loopback SMTP server that keeps what it receives, and a worker of this run's own (the e2e script starts only the API).
// The worker needs ATLAS_EMAIL_ALLOW_PRIVATE=1 to reach 127.0.0.1 and ATLAS_OUTBOX_RETRY_SECS=0 so retries are not spaced out.
const mails: string[] = []
const sockets = new Set<net.Socket>()
let smtp: net.Server | undefined
let worker: ChildProcess | undefined
let port = 0

function startSmtp(at = 0) {
  return new Promise<void>((resolve) => {
    smtp = net.createServer((s) => {
      sockets.add(s)
      s.on('close', () => sockets.delete(s))
      s.on('error', () => {})
      s.write('220 fake ESMTP\r\n')
      let buf = ''
      let data: string | null = null
      s.on('data', (chunk) => {
        buf += chunk.toString()
        let i
        while ((i = buf.indexOf('\r\n')) >= 0) {
          const line = buf.slice(0, i)
          buf = buf.slice(i + 2)
          if (data !== null) {
            if (line === '.') { mails.push(data); data = null; s.write('250 queued\r\n') } else data += line + '\n'
          } else if (/^EHLO/i.test(line)) s.write('250-fake\r\n250 8BITMIME\r\n')
          else if (/^DATA/i.test(line)) { data = ''; s.write('354 go\r\n') }
          else if (/^QUIT/i.test(line)) { s.write('221 bye\r\n'); s.end() }
          else s.write('250 ok\r\n')
        }
      })
    })
    smtp.listen(at, '127.0.0.1', () => { port = (smtp!.address() as net.AddressInfo).port; resolve() })
  })
}
const stopSmtp = () => new Promise<void>((resolve) => { sockets.forEach((s) => s.destroy()); smtp?.close(() => resolve()) })

test.beforeAll(async () => {
  await startSmtp()
  worker = spawn('../../target/debug/atlas-worker', [], {
    env: { ...process.env, DATABASE_URL: process.env.E2E_DATABASE_URL ?? process.env.DATABASE_URL, ATLAS_EMAIL_ALLOW_PRIVATE: '1', ATLAS_OUTBOX_RETRY_SECS: '0' },
    stdio: 'ignore',
  })
})
test.afterAll(async () => { worker?.kill(); await stopSmtp() })

test('an administrator sets up e-mail and the test e-mail reports the real server answer', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'E-mail', exact: true }).click()
  await expect(page.getByRole('heading', { name: 'E-mail', exact: true })).toBeVisible()
  await page.getByRole('switch', { name: /Allow people/ }).check()
  await page.getByLabel('Server').fill('127.0.0.1')
  // Choosing a security suggests its usual port, so pick it first and then type the port.
  await page.getByRole('combobox', { name: 'Security' }).click()
  await page.getByRole('option', { name: /None/ }).click()
  await page.getByLabel('Port').fill(String(port))
  await page.getByLabel('From name').fill('Acme Orders')
  await page.getByLabel('From address').fill('orders@acme.test')
  await page.getByLabel('Password').fill('never-shown-again')
  await page.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(page.getByText('E-mail settings saved')).toBeVisible()
  // The password is write-only: not in the page, only a note that one is saved.
  await page.reload()
  await expect(page.getByText('never-shown-again')).toHaveCount(0)

  await page.getByLabel('Send the test to').fill('me@example.test')
  await page.getByRole('button', { name: 'Send test e-mail' }).click()
  await expect(page.getByText(/accepted the test e-mail/)).toBeVisible()
  await expect.poll(() => mails.some((m) => m.includes('Atlas e-mail test'))).toBe(true)
  await page.context().close()
})

test('a purchase order is e-mailed through the worker and shows sent; with the server down it shows failed with the reason', async ({ browser }) => {
  const page = await loginAs(browser, 'carol', 'carol-dev')
  const nav = page.getByRole('navigation', { name: 'Main' })
  await nav.getByRole('link', { name: 'Purchase orders' }).click()
  await page.getByRole('link', { name: 'New purchase order' }).click()
  await page.getByRole('combobox', { name: 'Supplier' }).click()
  await page.getByRole('option').last().click()
  await page.getByLabel('Quantity 1').fill('3')
  await page.getByLabel('Unit price 1').fill('20')
  await page.getByRole('button', { name: 'Create draft' }).click()
  const heading = page.getByRole('heading', { name: /PO-\d+ draft/i })
  await expect(heading).toBeVisible()
  const number = /PO-\d+/.exec((await heading.textContent()) ?? '')?.[0] ?? ''
  const url = page.url()

  await page.getByRole('button', { name: 'Email', exact: true }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByLabel('Subject')).toHaveValue(new RegExp(number))
  // The PDF is attached unless the box is unticked.
  await expect(dialog.getByRole('checkbox', { name: /Attach PDF/ })).toBeChecked()
  // Header injection is refused, nothing is queued.
  await dialog.getByLabel('To', { exact: true }).fill('buyer@supplier.test, not-an-address')
  await dialog.getByRole('button', { name: 'Send e-mail' }).click()
  await expect(dialog.getByText(/not a valid e-mail address/)).toBeVisible()
  await dialog.getByLabel('To', { exact: true }).fill('buyer@supplier.test')
  await dialog.getByRole('button', { name: 'Send e-mail' }).click()
  await expect(page.getByText(/E-mail queued/)).toBeVisible()

  const row = page.getByRole('row', { name: new RegExp('buyer@supplier.test') })
  await expect(row.getByText('Sent', { exact: true })).toBeVisible({ timeout: 30_000 })
  await expect.poll(() => mails.filter((m) => m.includes(number) && m.includes('buyer@supplier.test'))).toHaveLength(1)
  // The mail is multipart with the text summary and a PDF named after the document, and the list shows the attachment.
  const sent = mails.find((m) => m.includes(number) && m.includes('buyer@supplier.test')) ?? ''
  expect(sent).toMatch(/Content-Type: multipart\/mixed/i)
  expect(sent).toMatch(/Content-Type: application\/pdf/i)
  expect(sent).toContain(`filename="Purchase-order-${number}.pdf"`)
  expect(sent).toContain('JVBERi0') // base64 of "%PDF-"
  await expect(row.getByText(`Purchase-order-${number}.pdf`)).toBeVisible()

  // The server goes away: the mail is retried and ends up failed, with the error text.
  await stopSmtp()
  await page.getByRole('button', { name: 'Email', exact: true }).click()
  await dialog.getByLabel('To', { exact: true }).fill('late@supplier.test')
  await dialog.getByRole('button', { name: 'Send e-mail' }).click()
  const failed = page.getByRole('row', { name: new RegExp('late@supplier.test') })
  await expect(failed.getByText('Failed', { exact: true })).toBeVisible({ timeout: 50_000 })
  await expect(failed.getByText(/\S{6,}/).last()).toBeVisible()

  // The organisation-wide log lists both.
  await nav.getByRole('link', { name: 'Sent e-mails', exact: true }).click()
  await expect(page.getByRole('row', { name: new RegExp('late@supplier.test') })).toBeVisible()
  await expect(page.getByRole('row', { name: new RegExp('buyer@supplier.test') })).toBeVisible()
  expect(url).toContain('/purchase-orders/')
  await page.context().close()
})
