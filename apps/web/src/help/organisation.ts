import type { HelpTopic } from './types'

export const setup: HelpTopic = {
  id: 'setup',
  title: 'Setup',
  path: '/setup',
  purpose: 'A checklist of what your organisation still needs before daily work. It reads your real data, so it is always current.',
  how: [
    'On a new organisation you first pick a starter pack. It creates your company, a starter chart of accounts, twelve monthly fiscal periods, units and a warehouse.',
    'Everything the pack creates can be changed afterwards.',
    'Ticked items are done; each open item links to the page where you finish it.',
  ],
  steps: [
    'Enter your organisation name, country, currency and the month your fiscal year starts.',
    'Choose the pack closest to your business.',
    'Choose Set up my organisation.',
    'Work down the checklist.',
  ],
  example: {
    title: 'A trading business in Germany',
    text: 'Name "Brandt Handel GmbH", country DE, currency EUR, year starts January, then the pack that matches a business that buys and resells goods.',
  },
  keywords: 'wizard first run onboarding starter pack checklist',
}

export const organisation: HelpTopic = {
  id: 'organisation',
  title: 'Organisation',
  path: '/organisation',
  purpose: 'Your organisation’s name, web address and how colleagues join it.',
  how: [
    'The address (slug) is where your people sign in. Changing it stops the old address at once; nothing redirects.',
    'You can add an address of your own, such as erp.acme.com, once you prove you control it.',
    'Joining by email domain lets colleagues ask to join; their requests wait on the Users page for approval.',
    'Joining by themselves needs email, which this installation cannot send yet.',
  ],
  steps: [
    'Check the name and address, then Save.',
    'Optional: add your own domain and follow the instructions to verify it.',
    'Choose who may join, the email domains, and the role they get.',
  ],
  example: {
    title: 'Colleagues request, you approve',
    text: 'Domain acme.example, joining set to "People ask, an administrator approves", role Viewer. Dana signs up with dana@acme.example; her request appears on the Users page and you Approve it.',
  },
  keywords: 'name address slug domain subdomain join sign-up',
}

export const companies: HelpTopic = {
  id: 'companies',
  title: 'Companies and fiscal years',
  path: '/companies',
  purpose: 'The legal entities in your organisation, and the fiscal year each posts into.',
  how: [
    'Orders, numbering and warehouses belong to a company.',
    'Documents can only be posted into an open fiscal year.',
    'Invoices, credit notes, journal entries, receipts and payments are numbered without gaps per company and year, such as CI-2026-000001.',
    'A year closes only when all its periods are closed.',
  ],
  steps: [
    'Add a company with its legal name.',
    'Add a fiscal year (leave dates empty to follow on from the latest).',
    'Add or review its periods under Periods in Finance.',
  ],
  example: {
    title: 'Next year',
    text: 'Company "Brandt Handel GmbH" has 2026. Add a year labelled 2027 and leave the dates empty: it runs 1 Jan to 31 Dec 2027.',
  },
  keywords: 'legal entity fiscal year numbering close reopen',
}

export const currencies: HelpTopic = {
  id: 'currencies',
  title: 'Currencies',
  path: '/currencies',
  purpose: 'Each company’s base currency and the exchange rates used to turn foreign-currency documents into it.',
  how: [
    'Foreign-currency invoices post to the ledger in the base currency, from the rate saved on the document.',
    'The base currency cannot change once entries exist in another currency; the server says why.',
    'Rates are daily reference rates, not live prices. Stored rates are never changed; a newer one is added.',
    'The ECB fetch is off until you switch it on. Atlas contacts nobody before that.',
  ],
  steps: [
    'Check the base currency of each company.',
    'Add rates by hand, or switch on the daily ECB fetch.',
    'Use Convert an amount to check a rate.',
  ],
  example: {
    title: 'A dollar rate',
    text: 'From USD to EUR, rate 0.9215, dated 2026-03-02. A 1,000 USD invoice on that date is booked as 921.50 EUR.',
  },
  keywords: 'exchange rate ecb base currency fx iso 4217',
}

export const partners: HelpTopic = {
  id: 'partners',
  title: 'Partners',
  path: '/partners',
  purpose: 'Companies connected to yours on Atlas, so you can send them purchase orders and they can answer.',
  how: [
    'You invite from a supplier or customer record, not from this page.',
    'The connection works once they accept.',
    'Revoke ends an active connection for both organisations; Withdraw cancels an invitation not yet accepted.',
  ],
  steps: [
    'Open a supplier (or customer).',
    'Choose Invite to Atlas.',
    'Pass the invitation on and wait for them to accept.',
    'Their status then shows here.',
  ],
  example: {
    title: 'Connect a supplier',
    text: 'Open the supplier "Nordholz Timber", choose Invite to Atlas, send the link to their purchasing contact. Once accepted, your orders to them can be answered on Atlas.',
  },
  keywords: 'network trading partner connected supplier customer invite revoke',
}

export const branding: HelpTopic = {
  id: 'branding',
  title: 'Branding',
  path: '/branding',
  purpose: 'How your organisation looks on printed documents: logo, legal name, address, footer and terms.',
  how: [
    'The logo is PNG, JPEG, WebP or plain SVG, up to 512 KB, printed in every document header.',
    'An empty legal name falls back to the organisation name.',
    'Terms are printed under the lines of that kind of document.',
    'To get a file, use Print on a document and Save as PDF.',
    'Printed documents end with signature lines for the people the record names, with role, date and their saved signature picture, which is not a legal e-signature.',
  ],
  steps: [
    'Upload your logo.',
    'Fill the legal name, address and tax or registration number.',
    'Add footer text and any terms.',
    'Save, then print a document to check it.',
  ],
  example: {
    title: 'Invoice terms',
    text: 'Under customer invoices: "Payment within 30 days of the invoice date. Late payment bears interest of 1% per month."',
  },
  keywords: 'logo letterhead print pdf colour terms footer legal',
}

export const modules: HelpTopic = {
  id: 'modules',
  title: 'Modules',
  path: '/modules',
  purpose: 'Choose which parts of Atlas your organisation uses.',
  how: [
    'Turning a module off hides it for everyone at once and deletes nothing.',
    'A module that another needs cannot be turned off while that one is on. Procurement needs Inventory, for example.',
    'Core modules (Administration, Master data, Reports) have no switch.',
    'Maintenance and People are listed as coming; there is nothing to turn on yet.',
  ],
  steps: [
    'Find the module in the list.',
    'Choose Turn off or Turn on.',
    'Confirm when asked.',
  ],
  example: {
    title: 'No manufacturing',
    text: 'A distributor with no production turns off Manufacturing. Bills of materials and production orders disappear from the menu; turning it on again brings the data back.',
  },
  keywords: 'enable disable switch apps features',
}
