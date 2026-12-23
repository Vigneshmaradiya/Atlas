import { spawn, type ChildProcess } from 'node:child_process'
import net from 'node:net'
import { expect, test, type APIRequestContext } from '@playwright/test'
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

/** A person's API calls with their own bearer token. A temporary password is replaced on the way in (`newPassword`). */
async function apiAs(request: APIRequestContext, email: string, password: string, newPassword?: string) {
  const res = await request.post('/api/auth/login', { data: { email, password, ...(newPassword ? { new_password: newPassword } : {}) } })
  expect(res.ok(), await res.text()).toBeTruthy()
  const token = (await res.json()).access_token as string
  return async (method: 'GET' | 'POST', path: string, data?: unknown, headers: Record<string, string> = {}) =>
    request.fetch(`/api${path}`, { method, data, headers: { authorization: `Bearer ${token}`, ...headers } })
}

const mailsTo = (who: string) => mails.filter((m) => m.includes(who))

test('Send again queues the same mail once, with the same PDF, and a double click makes one mail', async ({ browser, request }) => {
  // The previous test stopped the mail server: bring it back on the same address.
  await startSmtp(port)
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Sent e-mails', exact: true }).click()
  const rows = page.getByRole('row', { name: /late@supplier.test/ })
  await expect(rows).toHaveCount(1)
  await expect(rows.getByText('Failed', { exact: true })).toBeVisible()
  expect(mailsTo('late@supplier.test')).toHaveLength(0)

  await rows.getByRole('button', { name: 'Send again' }).dblclick()
  await expect(page.getByText(/E-mail queued again/).first()).toBeVisible()
  await expect(rows).toHaveCount(2)
  await expect(rows.filter({ has: page.getByText('Sent', { exact: true }) })).toHaveCount(1, { timeout: 30_000 })
  // Exactly one mail went out, with the PDF; a double click did not send two.
  await page.waitForTimeout(2000)
  expect(mailsTo('late@supplier.test')).toHaveLength(1)
  expect(mailsTo('late@supplier.test')[0]).toContain('JVBERi0')
  // The new mail is a sent one: it can be sent again too, and a still-waiting one has no button.
  await expect(rows.filter({ has: page.getByText('Sent', { exact: true }) }).getByRole('button', { name: 'Send again' })).toBeVisible()
  await page.screenshot({ path: 'test-results/email-send-again.png', fullPage: true })

  // The API: the same key twice is one mail; another organisation cannot see the mail; a person without the document's read
  // permission is refused, while one who may send that document type is not.
  const carol = await apiAs(request, 'carol@acme.test', 'carol-dev')
  const list = await (await carol('GET', '/email/messages?limit=200')).json()
  const failed = list.find((m: { status: string; to_addresses: string[] }) => m.status === 'failed' && m.to_addresses.includes('late@supplier.test'))
  const key = `again-${Date.now()}`
  const a = await carol('POST', '/email/messages/resend', { message_id: failed.id }, { 'Idempotency-Key': key })
  const b = await carol('POST', '/email/messages/resend', { message_id: failed.id }, { 'Idempotency-Key': key })
  expect([a.status(), b.status()]).toEqual([202, 202])
  expect(b.headers()['idempotent-replay']).toBe('true')
  expect((await b.json()).id).toBe((await a.json()).id)
  const other = await carol('POST', '/email/messages/resend', { message_id: failed.id }, { 'Idempotency-Key': key + '-other' })
  expect((await other.json()).id).not.toBe((await a.json()).id) // a new key is a new, deliberate send
  const bob = await apiAs(request, 'bob@globex.test', 'bob-dev')
  expect((await bob('POST', '/email/messages/resend', { message_id: failed.id })).status()).toBe(404)

  const role = await (await carol('POST', '/roles', { name: `mailer-${Date.now()}`, permissions: ['email.send', 'purchase_order.read'] })).json()
  const email = `mailer-${Date.now()}@acme.test`
  const created = await (await carol('POST', '/users', { email, display_name: 'Mailer', role_ids: [role.id] })).json()
  const mailer = await apiAs(request, email, created.temporary_password, 'Quartz-Pluto-7391!')
  expect((await mailer('POST', '/email/messages/resend', { message_id: failed.id })).status()).toBe(202)
  await page.context().close()
})

test('a supplier statement is e-mailed with its PDF, needs finance.read, and another organisation cannot use the supplier', async ({ request }) => {
  const carol = await apiAs(request, 'carol@acme.test', 'carol-dev')
  const supplier = (await (await carol('GET', '/suppliers?limit=1')).json()).items[0]
  const company = (await (await carol('GET', '/companies')).json())[0]
  const send = (who: typeof carol, extra: Record<string, unknown>, key?: string) =>
    who('POST', '/email/messages', {
      doc_type: 'supplier_statement', doc_id: supplier.id, to: ['accounts@supplier.test'], subject: 'Your statement', message: 'Please find your statement.',
      statement: { company_id: company.id, currency: 'INR', from: '2026-01-01', to: '2026-12-31' }, ...extra,
    }, key ? { 'Idempotency-Key': key } : {})

  // The dialog's defaults come from the statement's supplier.
  const ctx = await carol('GET', `/email/context?doc_type=supplier_statement&doc_id=${supplier.id}&company_id=${company.id}&currency=INR&from=2026-01-01&to=2026-12-31`)
  expect(ctx.status()).toBe(200)
  expect((await ctx.json()).subject).toContain('Supplier statement')
  // No period: refused.
  expect((await send(carol, { statement: undefined })).status()).toBe(422)

  const sent = await send(carol, {}, `stmt-${Date.now()}`)
  expect(sent.status(), await sent.text()).toBe(202)
  const message = await sent.json()
  expect(message).toMatchObject({ doc_type: 'supplier_statement', doc_id: supplier.id, attachment_name: expect.stringMatching(/^Supplier-statement-INR-2026-01-01-to-2026-12-31\.pdf$/) })
  await expect.poll(async () => {
    const m = (await (await carol('GET', '/email/messages?limit=200')).json()).find((x: { id: string }) => x.id === message.id)
    return `${m.status} ${m.last_error ?? ''}`
  }, { timeout: 30_000 }).toBe('sent ')
  await expect.poll(() => mailsTo('accounts@supplier.test').length, { timeout: 10_000 }).toBe(1)
  const mail = mailsTo('accounts@supplier.test')[0]
  expect(mail).toContain('Supplier-statement-INR-2026-01-01-to-2026-12-31.pdf') // the long name may be folded across header lines
  expect(mail).toContain('JVBERi0')
  // It is listed under the supplier, and can be sent again.
  const under = await (await carol('GET', `/email/messages?doc_type=supplier_statement&doc_id=${supplier.id}`)).json()
  expect(under.map((m: { id: string }) => m.id)).toContain(message.id)
  // A reader of another document type cannot read the statement log by passing the supplier's id as theirs.
  expect(await (await carol('GET', `/email/messages?doc_type=purchase_order&doc_id=${supplier.id}`)).json()).toEqual([])
  // A currency that is not 3 letters is a plain 422, never a server error.
  expect((await send(carol, { statement: { company_id: company.id, currency: 'X'.repeat(40), from: '2026-01-01', to: '2026-12-31' } })).status()).toBe(422)

  // Sending needs the permission to see the statement (finance.read), not just email.send and another document's read.
  const role = await (await carol('POST', '/roles', { name: `nofinance-${Date.now()}`, permissions: ['email.send', 'purchase_order.read'] })).json()
  const email = `nofinance-${Date.now()}@acme.test`
  const created = await (await carol('POST', '/users', { email, display_name: 'No finance', role_ids: [role.id] })).json()
  const limited = await apiAs(request, email, created.temporary_password, 'Quartz-Pluto-7391!')
  expect((await send(limited, {})).status()).toBe(403)
  expect((await limited('GET', `/email/context?doc_type=supplier_statement&doc_id=${supplier.id}&company_id=${company.id}&currency=INR&from=2026-01-01&to=2026-12-31`)).status()).toBe(403)
  // ... and not to send the resend of a statement either.
  expect((await limited('POST', '/email/messages/resend', { message_id: message.id })).status()).toBe(403)

  // Another organisation's supplier id is refused, and nothing is queued for it.
  const bob = await apiAs(request, 'bob@globex.test', 'bob-dev')
  const bobCompany = (await (await bob('GET', '/companies')).json())[0]
  const theirs = await bob('POST', '/email/messages', {
    doc_type: 'supplier_statement', doc_id: supplier.id, to: ['x@y.test'], subject: 'S', message: 'M',
    statement: { company_id: bobCompany.id, currency: 'INR', from: '2026-01-01', to: '2026-12-31' },
  })
  expect(theirs.status()).toBe(404)
  await new Promise((r) => setTimeout(r, 2000))
  expect(mailsTo('x@y.test')).toHaveLength(0)
})

test('the dialog warns, before sending, about characters the PDF cannot draw', async ({ browser, request }) => {
  const carol = await apiAs(request, 'carol@acme.test', 'carol-dev')
  const made = await carol('POST', '/suppliers', { code: `HINDI${Date.now() % 100000}`, name: 'श्री राम Traders', email: 'ram@supplier.test' })
  expect(made.ok(), await made.text()).toBeTruthy()
  const page = await loginAs(browser, 'carol', 'carol-dev')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Purchase orders' }).click()
  await page.getByRole('link', { name: 'New purchase order' }).click()
  await page.getByRole('combobox', { name: 'Supplier' }).click()
  await page.getByRole('option', { name: /राम/ }).click()
  await page.getByLabel('Quantity 1').fill('2')
  await page.getByLabel('Unit price 1').fill('5')
  await page.getByRole('button', { name: 'Create draft' }).click()
  await expect(page.getByRole('heading', { name: /PO-\d+ draft/i })).toBeVisible()
  await page.getByRole('button', { name: 'Email', exact: true }).click()
  const dialog = page.getByRole('dialog')
  const warning = dialog.getByText(/cannot draw these characters/)
  await expect(warning).toBeVisible()
  await expect(warning).toContainText('श')
  await expect(warning.locator('strong')).not.toContainText('T') // Latin letters are drawn, so they are not named
  await page.screenshot({ path: 'test-results/email-dialog-warning.png' })
  // The warning is about the PDF: unticking Attach PDF removes it.
  await dialog.getByRole('checkbox', { name: /Attach PDF/ }).uncheck()
  await expect(warning).toHaveCount(0)
  await page.context().close()
})
