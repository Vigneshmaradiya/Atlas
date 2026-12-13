import type { HelpTopic } from './types'

export const postingRules: HelpTopic = {
  id: 'posting-rules',
  title: 'Finance settings and posting rules',
  path: '/finance-settings',
  purpose: 'Choose which ledger accounts invoices, payments, receipts and stock movements post to.',
  how: [
    'Without the account mapping, posting a supplier invoice is refused.',
    'Each account must be of the type shown: the payable account is a liability, the bank an asset, and so on.',
    'A stock posting rule is on only when both its debit and credit account are chosen. A row left on Not set posts nothing.',
    'Posting needs an open fiscal period covering today.',
    'The match tolerance applies to every company; 0 means an exact match.',
  ],
  steps: [
    'Pick the company.',
    'Choose the six accounts under Account mapping.',
    'Under Stock posting rules, choose Suggest from starter chart, then adjust.',
    'Save each section.',
  ],
  example: {
    title: 'A goods receipt',
    text: 'Debit your Inventory account, credit your Goods received not invoiced account. Receiving 10 items at 5.00 posts 50.00 to each; the supplier invoice later clears the second account.',
  },
  keywords: 'account mapping payable grni bank tolerance stock inventory ledger',
}

export const fiscalPeriods: HelpTopic = {
  id: 'fiscal-periods',
  title: 'Fiscal periods',
  path: '/fiscal-periods',
  purpose: 'The months or quarters you can post into. A closed period accepts no new entries.',
  how: [
    'An entry can only be posted into an open period that covers its date.',
    'Periods of one company cannot overlap.',
    'Closing and reopening are recorded in the audit trail; reopening needs its own permission.',
    'A fiscal year (on Companies) closes only when all its periods are closed.',
  ],
  steps: [
    'Choose the company.',
    'Choose New period and give it a name and dates.',
    'Close a period once everything in it is posted.',
  ],
  example: {
    title: 'A monthly period',
    text: 'Name 2026-03, from 2026-03-01 to 2026-03-31. Once March is finished and posted, press Close.',
  },
  keywords: 'period close reopen month year',
}

export const approvalPolicy: HelpTopic = {
  id: 'approval-policy',
  title: 'Approval policy',
  path: '/approval-policy',
  purpose: 'The built-in rules for who approves a purchase order, and when a requisition needs two approvers.',
  how: [
    'Step 1 always applies to every order, so its amount is fixed at 0. Later steps start from higher amounts.',
    'Only the last step can be removed, so the amounts always rise.',
    'Each person decides at most one step, and never their own order.',
    'If you activate a workflow for purchase orders or requisitions, it replaces these rules for that type.',
  ],
  steps: [
    'Choose the policy currency.',
    'Choose Add step and enter the order total it starts at.',
    'Choose who approves it.',
    'Save policy.',
  ],
  example: {
    title: 'Two levels',
    text: 'Step 1 from 0, anyone who can approve. Step 2 from 5,000 EUR, the Admin role. A 3,000 EUR order needs step 1; a 6,000 EUR order needs both steps.',
  },
  keywords: 'thresholds steps approvers limits requisition',
}
