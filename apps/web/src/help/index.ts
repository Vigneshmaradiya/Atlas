import { approvalPolicy, budgetVsActual, cashFlow, exchangeDifferences, fiscalPeriods, postingRules, revaluation, statements } from './finance'
import { ai, customFields, data, email, imports, webhooks } from './integrations'
import { customers, products, purchaseOrders, quotations, requisitions, salesOrders, suppliers, warehouses } from './lists'
import { branding, companies, currencies, modules, organisation, partners, setup } from './organisation'
import { roles, users } from './people'
import { reports, savedViews } from './reports'
import type { HelpTopic } from './types'
import { workflows } from './workflows'

export type { HelpTopic } from './types'
export { gettingStarted, search } from './start'
import { search } from './start'

/** Every topic, grouped the way /help lists them. */
export const HELP_GROUPS: { label: string; topics: HelpTopic[] }[] = [
  { label: 'Buying', topics: [requisitions, purchaseOrders, suppliers, approvalPolicy, workflows] },
  { label: 'Selling', topics: [quotations, salesOrders, customers] },
  { label: 'Products and stock', topics: [products, warehouses, savedViews] },
  { label: 'Finance', topics: [postingRules, fiscalPeriods, statements, cashFlow, budgetVsActual, currencies, exchangeDifferences, revaluation, companies] },
  { label: 'People and access', topics: [users, roles, organisation, partners] },
  { label: 'Find your way', topics: [search] },
  { label: 'Set up and connect', topics: [setup, modules, customFields, branding, webhooks, email, imports, data, ai, reports] },
]

export const HELP_TOPICS: HelpTopic[] = HELP_GROUPS.flatMap((g) => g.topics)
