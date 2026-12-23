import type { SpaceId } from '@/modules/types'
import { ArrowRightLeft, BookOpen, ClipboardCheck, ClipboardList, ReceiptText, FilePlus2, FileSignature, ScrollText, ShoppingCart, type LucideIcon } from 'lucide-react'

/** "Create" shortcuts, shared by the command palette and Home. An action shows only to users holding its permission. */
export type QuickAction = { to: string; label: string; permission: string; space: SpaceId; icon: LucideIcon; keywords: string }

export const QUICK_ACTIONS: QuickAction[] = [
  { to: '/purchase-orders/new', space: 'buying', label: 'New purchase order', permission: 'purchase_order.write', icon: FilePlus2, keywords: 'create buy po' },
  { to: '/requisitions/new', space: 'buying', label: 'New requisition', permission: 'requisition.write', icon: ClipboardList, keywords: 'create request buy' },
  { to: '/sales-orders/new', space: 'selling', label: 'New sales order', permission: 'sales_order.write', icon: ShoppingCart, keywords: 'create sell so' },
  { to: '/quotations/new', space: 'selling', label: 'New quotation', permission: 'quotation.write', icon: FileSignature, keywords: 'create quote offer' },
  { to: '/supplier-invoices/new', space: 'accounting', label: 'New supplier invoice', permission: 'supplier_invoice.write', icon: ScrollText, keywords: 'create bill payable' },
  { to: '/customer-invoices/new', space: 'accounting', label: 'New customer invoice', permission: 'customer_invoice.write', icon: ReceiptText, keywords: 'create bill receivable sell' },
  { to: '/journal-entries/new', space: 'accounting', label: 'New journal entry', permission: 'journal.write', icon: BookOpen, keywords: 'create post ledger debit credit' },
  { to: '/stock-counts/new', space: 'warehouse', label: 'New stock count', permission: 'stock.count', icon: ClipboardCheck, keywords: 'create physical inventory cycle count' },
  { to: '/stock-transfers/new', space: 'warehouse', label: 'New stock transfer', permission: 'stock.transfer', icon: ArrowRightLeft, keywords: 'create move warehouse' },
]
