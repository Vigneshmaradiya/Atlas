import type { HelpTopic } from './types'

export const workflows: HelpTopic = {
  id: 'workflows',
  title: 'Workflows',
  path: '/workflows',
  purpose: 'Decide who must approve each kind of document. The server enforces it, so a step cannot be skipped.',
  how: [
    'Each document type has one active workflow. Activating a new version replaces it for documents that have not started approval.',
    'Step 1 applies to every document. Later steps add a condition (amount, company or warehouse) and are skipped when it does not match.',
    'The creator never approves their own document, and one person decides at most one step.',
    'Documents already in approval finish under the version they started with.',
  ],
  steps: [
    'Choose a document type.',
    'Start from a template, or choose an approver for step 1.',
    'Add steps for larger or special documents.',
    'Read the plain-words list to check it says what you mean.',
    'Activate it, then try an amount under Who would approve?',
  ],
  example: {
    title: 'Second approver above an amount',
    text: 'Step 1: the Approver role. Step 2: from 10,000 EUR, the Admin role. A 4,000 EUR order needs one approval; a 12,000 EUR order needs two, from two different people.',
  },
  notBuilt: 'sales orders, customer invoices and journal entries can be defined but their actions do not check the workflow yet.',
  keywords: 'approval approver steps conditions sign-off segregation of duties version template',
}
