import { BookOpen, CalendarRange, Clock, FileText, HandCoins, ListTree, Percent, Receipt, ReceiptText, Scale, Settings, Users, Wallet } from 'lucide-react'
import { lazy } from 'react'
import type { ModuleManifest } from '../types'

export const finance: ModuleManifest = {
  id: 'finance',
  nav: {
    label: 'Finance',
    space: 'accounting',
    items: [
      { to: '/journal-entries', label: 'Journal entries', icon: BookOpen, permission: 'finance.read', keywords: 'ledger post debit credit reversal' },
      { to: '/accounts', label: 'Accounts', icon: ListTree, permission: 'finance.read', keywords: 'chart of accounts gl' },
      { to: '/fiscal-periods', label: 'Periods', icon: CalendarRange, permission: 'finance.read', keywords: 'fiscal period close reopen' },
      { to: '/supplier-invoices', label: 'Supplier invoices', icon: FileText, permission: 'finance.read', keywords: 'accounts payable invoice three-way match' },
      { to: '/supplier-payments', label: 'Payments', icon: Wallet, permission: 'finance.read', keywords: 'accounts payable pay supplier bank' },
      { to: '/payables-aging', label: 'Payables aging', icon: Clock, permission: 'finance.read', keywords: 'open items overdue due buckets' },
      { to: '/customer-invoices', label: 'Customer invoices', icon: ReceiptText, permission: 'customer_invoice.read', keywords: 'accounts receivable invoice bill sales order delivery' },
      { to: '/customer-receipts', label: 'Receipts', icon: HandCoins, permission: 'customer_invoice.read', keywords: 'accounts receivable customer payment collect bank' },
      { to: '/receivables-aging', label: 'Receivables aging', icon: Receipt, permission: 'customer_invoice.read', keywords: 'open items overdue due buckets customers owe' },
      { to: '/customer-statement', label: 'Customer statement', icon: Users, permission: 'customer_invoice.read', keywords: 'account statement balance owed customer' },
      { to: '/finance-settings', label: 'Finance settings', icon: Settings, permission: 'finance.read', keywords: 'account mapping payable grni bank tolerance posting rules stock inventory cogs' },
      { to: '/trial-balance', label: 'Trial balance', icon: Scale, permission: 'finance.read', keywords: 'balances totals report' },
      { to: '/tax-codes', label: 'Tax codes', icon: Percent, permission: 'tax_code.read', keywords: 'vat gst sales tax rate group exempt exemption rounding preset input output' },
      { to: '/tax-summary', label: 'Tax summary', icon: Scale, permission: 'tax_report.read', keywords: 'vat gst return output input net payable report' },
    ],
  },
  routes: [
    { path: 'journal-entries', page: lazy(() => import('./pages/Journals')) },
    { path: 'journal-entries/new', page: lazy(() => import('./pages/JournalForm')) },
    { path: 'journal-entries/:id', page: lazy(() => import('./pages/JournalDetail')) },
    { path: 'accounts', page: lazy(() => import('./pages/Accounts')) },
    { path: 'fiscal-periods', page: lazy(() => import('./pages/Periods')) },
    { path: 'supplier-invoices', page: lazy(() => import('./pages/SupplierInvoices')) },
    { path: 'supplier-invoices/new', page: lazy(() => import('./pages/SupplierInvoiceForm')) },
    { path: 'supplier-invoices/:id', page: lazy(() => import('./pages/SupplierInvoiceDetail')) },
    { path: 'supplier-payments', page: lazy(() => import('./pages/SupplierPayments')) },
    { path: 'customer-invoices', page: lazy(() => import('./pages/CustomerInvoices')) },
    { path: 'customer-invoices/new', page: lazy(() => import('./pages/CustomerInvoiceForm')) },
    { path: 'customer-invoices/:id', page: lazy(() => import('./pages/CustomerInvoiceDetail')) },
    { path: 'customer-receipts', page: lazy(() => import('./pages/CustomerReceipts')) },
    { path: 'receivables-aging', page: lazy(() => import('./pages/ReceivablesAging')) },
    { path: 'customer-statement', page: lazy(() => import('./pages/CustomerStatement')) },
    { path: 'payables-aging', page: lazy(() => import('./pages/Aging')) },
    { path: 'finance-settings', page: lazy(() => import('./pages/FinanceSettings')) },
    { path: 'trial-balance', page: lazy(() => import('./pages/TrialBalance')) },
    { path: 'tax-codes', page: lazy(() => import('./pages/TaxCodes')) },
    { path: 'tax-summary', page: lazy(() => import('./pages/TaxSummary')) },
  ],
}
