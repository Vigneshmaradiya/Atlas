import { useMutation, useQueryClient } from '@tanstack/react-query'
import { AlertTriangle, CheckCircle2, ClipboardCheck, Clock, Handshake, PackageX, XCircle, type LucideIcon } from 'lucide-react'
import { done } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'

export type Notification = components['schemas']['Notification']

/** The icon and colour that say what kind of news it is, so a list scans without reading. */
export const KIND: Record<string, { icon: LucideIcon; tone: string; label: string }> = {
  approval_requested: { icon: ClipboardCheck, tone: 'text-primary', label: 'Needs your decision' },
  document_approved: { icon: CheckCircle2, tone: 'text-success', label: 'Approved' },
  document_rejected: { icon: XCircle, tone: 'text-destructive', label: 'Sent back or rejected' },
  low_stock: { icon: AlertTriangle, tone: 'text-warning', label: 'Low stock' },
  production_shortage: { icon: PackageX, tone: 'text-warning', label: 'Shortage' },
  invoice_due: { icon: Clock, tone: 'text-warning', label: 'Invoice due soon' },
  invoice_overdue: { icon: Clock, tone: 'text-destructive', label: 'Invoice overdue' },
  partner_event: { icon: Handshake, tone: 'text-primary', label: 'From a partner' },
}

/** Marking read changes what the bell, the list and Home's queue show, so all of them are refreshed. */
export function useMarkRead() {
  const qc = useQueryClient()
  const refresh = () => void qc.invalidateQueries({ queryKey: ['notifications'] })
  const one = useMutation({
    mutationFn: (id: string) => done(api.POST('/notifications/{id}/read', { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const all = useMutation({ mutationFn: () => done(api.POST('/notifications/read-all')), onSuccess: refresh })
  return { one, all }
}

/** The same document can notify twice (a resubmission, two steps). Show it once per kind and target, newest first as sent. */
export function dedupeNotifications<T extends { kind: string; link?: string | null; title: string }>(items: T[]): T[] {
  const seen = new Set<string>()
  return items.filter((n) => { const k = `${n.kind}|${n.link ?? n.title}`; if (seen.has(k)) return false; seen.add(k); return true })
}
