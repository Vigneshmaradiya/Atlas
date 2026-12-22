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
    'Choose the accounts under Account mapping.',
    'Under Stock posting rules, choose Suggest from starter chart, then adjust.',
    'Save each section.',
  ],
  example: {
    title: 'A goods receipt',
    text: 'Debit your Inventory account, credit your Goods received not invoiced account. Receiving 10 items at 5.00 posts 50.00 to each; the supplier invoice later clears the second account.',
  },
  keywords: 'account mapping payable grni bank tolerance stock inventory ledger',
}

export const exchangeDifferences: HelpTopic = {
  id: 'exchange-differences',
  title: 'Exchange gains and losses',
  path: '/finance-settings',
  purpose: 'Paying or collecting a foreign-currency invoice at a different rate than it was booked at leaves a gain or loss.',
  how: [
    'The payment or receipt form shows it before you save.',
    'Posting books the difference to the exchange gain or loss account, in the same entry.',
    'Without those two accounts, posting a foreign settlement is refused.',
    'The rate is the newest one on or before the payment date.',
  ],
  steps: [
    'Set both accounts in Finance settings.',
    'Add the day’s rate under Currencies.',
    'Enter the payment or receipt and read the preview.',
  ],
  example: {
    title: 'A dollar invoice',
    text: '100 USD booked at 83.50 is 8,350.00. Paid at 84.20 it is 8,420.00, so the payment posts 70.00 to the gain account.',
  },
  keywords: 'fx realised gain loss foreign currency settlement rate difference',
}

export const revaluation: HelpTopic = {
  id: 'revaluation',
  title: 'Month-end revaluation',
  path: '/revaluation',
  purpose: 'Value open foreign-currency invoices at the rate of a day, so the books show what they are worth then.',
  how: [
    'The list is a preview. Nothing is posted from it.',
    'Posting writes one entry on that day and its exact reversal the next day.',
    'A day can be revalued once. Both days need an open fiscal period.',
    'Payments in between settle at their own rate as usual.',
  ],
  steps: [
    'Add the rate for the day under Currencies.',
    'Pick the company and the last day of the month.',
    'Read the preview, then press Post revaluation.',
  ],
  example: {
    title: 'A dollar receivable',
    text: '50 USD booked at 83.50 is 4,175.00. At 84.20 it is 4,210.00. The entry adds 35.00 to receivables and to the gain account; next day it reverses.',
  },
  keywords: 'unrealised fx foreign currency month end gain loss auto reverse',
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

export const statements: HelpTopic = {
  id: 'financial-statements',
  title: 'Profit and loss, balance sheet',
  path: '/profit-loss',
  purpose: 'Revenue less expenses for a period, and what the company owns and owes on a date, from posted entries.',
  how: [
    'Only posted entries count; drafts never appear. Amounts are in the company base currency.',
    'The balance sheet adds the result so far to equity, so assets equal liabilities plus equity. The check line shows the difference.',
    'Click an account to see the posted lines behind its number (Account lines).',
    'Negative amounts are in parentheses. Export CSV saves the screen.',
  ],
  steps: ['Pick the company and the dates.', 'Optionally choose a comparison period.', 'Open an account to see its lines, or export.'],
  example: {
    title: 'A sale and a rent payment',
    text: 'A posted sale of 300.00 and rent of 30.50 give a net result of 269.50, which the balance sheet shows under equity as Result to date.',
  },
  notBuilt: 'No gross margin (there are no account report groups yet), no year-end close, no budget column (see Budget vs actual and Cash flow), no translation of entries in a foreign currency. Not a statutory format for any country.',
  keywords: 'income statement p&l financial position assets liabilities equity',
}

export const cashFlow: HelpTopic = {
  id: 'cash-flow',
  title: 'Cash flow statement',
  path: '/cash-flow',
  purpose: 'Where the cash of a period came from and went, starting from the net result and adding back what did not move cash.',
  how: [
    'Cash is the bank account chosen in Finance settings, with any accounts below it.',
    'Operating starts with the net result; a rise in receivables or stock reduces cash, a rise in payables adds to it.',
    'Financing is the change in equity accounts, such as capital paid in.',
    'The check line compares opening cash plus movement with the closing cash in the ledger. It must be zero.',
  ],
  steps: ['Choose the bank account in Finance settings.', 'Pick the company and the dates, and optionally a comparison.', 'Open an account to see the posted lines behind it.'],
  example: {
    title: 'A sale on credit',
    text: 'Capital of 1,000.00 is paid in, 300.00 is sold on credit and 150.50 of costs are paid. The net result is 149.50, receivables rise by 300.00 so operating cash is (150.50), financing is 1,000.00 and cash rises by 849.50.',
  },
  notBuilt: 'No investing section, no direct method, no foreign-currency entries. Not a statutory format.',
  keywords: 'cash flow statement indirect operating financing bank movement',
}

export const budgetVsActual: HelpTopic = {
  id: 'budget-vs-actual',
  title: 'Budget vs actual',
  path: '/budget-variance',
  purpose: 'Compares what a cost centre planned to spend with what was posted, for any period inside a budget year.',
  how: [
    'The current version of each budget is used. An annual amount counts a twelfth per month; a part month counts by its days.',
    'Variance is budget less actual; the percentage is that over the budget. Over is red, Under is green.',
    'A budget on a header account covers the accounts below it.',
    'Click an account to see the posted lines of that cost centre behind the actual.',
  ],
  steps: ['Pick the company, year, dates and optionally a cost centre.', 'Read the variance and percentage.', 'Open an account to see its lines.'],
  example: {
    title: 'Half a month',
    text: 'A budget of 1,200.00 a year is 100.00 for March. For 1 to 15 March it is 48.39; 100.00 spent gives a variance of (51.61), minus 106.67%.',
  },
  notBuilt: 'Budgets stay annual: no monthly phasing, no income budgets, no other currency than the actuals.',
  keywords: 'variance overspend underspend plan cost centre',
}
