import type { HelpTopic } from './types'

/** How to find things: the search box at the top of every page. */
export const search: HelpTopic = {
  id: 'search',
  title: 'Search',
  path: '/help',
  purpose: 'One box finds documents, people, pages, settings and help. Open it from the top bar, or press Ctrl K (Command K on a Mac).',
  how: [
    'Documents, products, people and other records show only if your role may read them.',
    'Pages and settings you cannot open are left out.',
    'Choosing a setting opens its page and highlights it.',
    'Dark mode and Sign out run straight from the box.',
  ],
  steps: [
    'Press Ctrl K or Command K, or choose the search box.',
    'Type a number, a name or a word such as smtp.',
    'Move with the arrow keys and press Enter.',
  ],
  example: { title: 'Find the mail server', text: 'Type smtp and choose SMTP server. E-mail settings opens with the server field highlighted.' },
  keywords: 'find command palette shortcut ctrl k command k jump look up',
}

/** The first-day path through Atlas, in the order the real screens need it. Plain data, like the topics. */
export type StartStep = { title: string; text: string; path: string }

export const gettingStarted: { title: string; intro: string; steps: StartStep[] } = {
  title: 'Getting started in 10 minutes',
  intro: 'From an empty organisation to a paid supplier invoice. Approving and posting always need a second person, so create at least two users.',
  steps: [
    { title: 'Set up the organisation', path: '/setup', text: 'Enter your name, country, currency and when your fiscal year starts, then pick a starter pack. It creates the company, chart of accounts, monthly periods, units and a warehouse.' },
    { title: 'Add users', path: '/users', text: 'Choose Add user, tick a role and copy the temporary password. Add a second person: nobody approves or posts their own document.' },
    { title: 'Create a supplier and a product', path: '/suppliers', text: 'Add a supplier with a code and name, then a product with a SKU, name and unit on the Products page.' },
    { title: 'Raise a purchase order', path: '/purchase-orders/new', text: 'Pick the supplier and warehouse, add a line with quantity and price, then Create draft.' },
    { title: 'Approve it', path: '/purchase-orders', text: 'Someone else opens the draft and chooses Approve. Who may approve is set under Approval policy or Workflows.' },
    { title: 'Receive the stock', path: '/purchase-orders', text: 'On the approved order, enter the quantities received and choose Receive. The stock appears in the warehouse.' },
    { title: 'Check the finance settings', path: '/finance-settings', text: 'Once per company: choose the payable, GRNI, expense and bank accounts. Posting needs an open fiscal period, which the starter pack created.' },
    { title: 'Enter the supplier invoice', path: '/supplier-invoices/new', text: 'Choose the approved order, check the quantities and prices, and Save draft. A second person opens it and chooses Post.' },
    { title: 'Pay it', path: '/supplier-payments', text: 'Under New payment pick the posted invoice and Pay in full, then Save draft payment. A second person chooses Post.' },
  ],
}
