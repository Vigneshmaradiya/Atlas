import type { HelpTopic } from './types'

export const requisitions: HelpTopic = {
  id: 'requisitions',
  title: 'Requisitions',
  path: '/requisitions',
  purpose: 'An internal request to buy something. Once approved it becomes a purchase order.',
  how: [
    'Anyone allowed to write requisitions can raise one; someone else approves it.',
    'Above an estimated amount set under Approval policy, two different approvers are needed.',
    'An active requisition workflow replaces that rule.',
    'Approving does not buy anything by itself: you then convert it to a purchase order.',
  ],
  steps: [
    'Choose New requisition and describe what you need.',
    'Enter quantities and an estimated amount.',
    'Save the draft and choose Submit for approval.',
    'Once approved, choose Convert to purchase order.',
  ],
  example: {
    title: 'Packaging for March',
    text: '2,000 cartons, estimated 1,800 EUR. One approver is enough unless your policy asks for two from 1,000 EUR.',
  },
  keywords: 'request buy internal approve',
}

export const purchaseOrders: HelpTopic = {
  id: 'purchase-orders',
  title: 'Purchase orders',
  path: '/purchase-orders',
  purpose: 'Orders to suppliers, from draft to approved to received.',
  how: [
    'A draft order is approved by someone other than its creator.',
    'Who approves comes from Approval policy, or from an active workflow if there is one.',
    'Only an approved order can receive goods and be invoiced.',
    'Send back returns an order to its creator with a reason.',
  ],
  steps: [
    'Add the supplier and a product first.',
    'Choose New purchase order, pick supplier and warehouse, add lines.',
    'Create the draft and ask someone else to approve it.',
    'Receive the goods, then enter the supplier invoice.',
  ],
  example: {
    title: 'An order for bolts',
    text: 'Supplier Acme Metals, 500 pieces of M8 bolts at 0.12 each: total 60.00. A second person approves it; you receive 500 into the Main warehouse.',
  },
  keywords: 'order buy supplier approve receive',
}

export const suppliers: HelpTopic = {
  id: 'suppliers',
  title: 'Suppliers',
  path: '/suppliers',
  purpose: 'Who you buy from. Every purchase order needs one.',
  how: [
    'Deactivate a supplier to stop new orders; their history stays.',
    'Invite a supplier to Atlas to connect to them as a partner.',
    'Custom fields can add extra information to the form.',
  ],
  steps: [
    'Choose Add supplier.',
    'Enter a code and a name; email and phone are optional.',
    'Save, then raise a purchase order for them.',
  ],
  example: {
    title: 'A first supplier',
    text: 'Code SUP-001, name Acme Metals, email sales@acme.example.',
  },
  keywords: 'vendor buy partner',
}

export const quotations: HelpTopic = {
  id: 'quotations',
  title: 'Quotations',
  path: '/quotations',
  purpose: 'Offers to customers. Once the customer accepts, make a sales order from it.',
  how: [
    'A sent quotation is frozen; you cannot edit it any more.',
    'Customer accepted records their yes; Customer rejected and Mark expired close it.',
    'The sales order is made from the accepted quotation and links back to it.',
  ],
  steps: [
    'Add the customer and a product first.',
    'Choose a new quotation, pick the customer and add lines.',
    'Choose Mark as sent, then Customer accepted when they agree.',
    'Choose Make sales order.',
  ],
  example: {
    title: 'An offer for bolts',
    text: 'Customer Globex Ltd, 200 pieces of M8 bolts at 0.25 each: total 50.00, valid until the end of the month.',
  },
  keywords: 'offer quote customer sell',
}

export const salesOrders: HelpTopic = {
  id: 'sales-orders',
  title: 'Sales orders',
  path: '/sales-orders',
  purpose: 'What customers have bought. Confirm an order to commit to it, then deliver it from stock.',
  how: [
    'A customer’s credit limit, if set, is checked when you confirm. Confirming over it needs its own permission.',
    'You can deliver in part or in full; each delivery takes stock out of a warehouse.',
    'An order made from a quotation shows a link back to it.',
  ],
  steps: [
    'Create an order directly, or from an accepted quotation.',
    'Choose Confirm order.',
    'Choose Deliver for what is ready.',
    'Choose Create invoice to bill the customer.',
  ],
  example: {
    title: 'A partial delivery',
    text: 'Order for 200 bolts, 120 in stock: deliver 120 now and the other 80 when more arrives.',
  },
  keywords: 'order customer deliver sell',
}

export const customers: HelpTopic = {
  id: 'customers',
  title: 'Customers',
  path: '/customers',
  purpose: 'Who you sell to, with payment terms and an optional credit limit.',
  how: [
    'Payment terms are in days; the credit limit is optional.',
    'Sales orders are checked against the credit limit.',
    'Deactivate a customer to stop new orders; history stays.',
  ],
  steps: [
    'Choose Add customer.',
    'Enter a code and name, then terms and limit if you have them.',
    'Save, then make a quotation or sales order.',
  ],
  example: {
    title: 'A customer with terms',
    text: 'Code CUS-001, Globex Ltd, payment terms 30 days, credit limit 50,000.00.',
  },
  keywords: 'client sell credit limit payment terms',
}

export const products: HelpTopic = {
  id: 'products',
  title: 'Products',
  path: '/products',
  purpose: 'Items you buy, stock and sell. Orders and stock refer to them.',
  how: [
    'Each product is counted in one unit, such as pieces or kilograms.',
    'Orders can use other units if you define how they convert (Unit conversions).',
    'Deactivate a product to stop using it; history stays.',
  ],
  steps: [
    'Choose Add product.',
    'Enter a SKU, a name and the unit.',
    'Save, then add it to an order.',
  ],
  example: {
    title: 'A bolt sold by the box',
    text: 'SKU BOLT-M8, name M8 bolt, unit PCS. A conversion of 1 BOX = 12 PCS lets orders use boxes.',
  },
  keywords: 'items sku unit stock',
}

export const warehouses: HelpTopic = {
  id: 'warehouses',
  title: 'Warehouses',
  path: '/warehouses',
  purpose: 'Where stock is held. Goods are received into a warehouse of the company that ordered them.',
  how: [
    'A warehouse belongs to one company.',
    'Stock balances, transfers and counts work per warehouse.',
    'A transfer moves stock between two warehouses of the same company.',
  ],
  steps: [
    'Choose Add warehouse.',
    'Give it a code and a name.',
    'Pick it on a purchase order to receive goods there.',
  ],
  example: {
    title: 'A second site',
    text: 'Code MAIN, name Main warehouse, and code EAST, name East depot. Transfer 100 bolts from MAIN to EAST.',
  },
  keywords: 'stock location store',
}
