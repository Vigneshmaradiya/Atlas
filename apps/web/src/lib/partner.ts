import { useQuery } from '@tanstack/react-query'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import type { components } from '@/api/schema'
import { useMe } from '@/shell/me'

export type PartnerLink = components['schemas']['PartnerLink']
export type Kind = 'supplier' | 'customer'

/** The caller's connections and invitations (one request, shared by every badge on a page). */
export function usePartnerLinks() {
  const { can } = useMe()
  return useQuery({ queryKey: ['partner-links'], enabled: can('partner.read'), queryFn: () => ok(api.GET('/partners/links')) })
}

/** The open link (invited or active) of one supplier or customer record, if any; otherwise the newest closed one. */
export function linkOf(links: PartnerLink[] | undefined, kind: Kind, partyId: string) {
  const mine = (links ?? []).filter((l) => l.local_kind === kind && l.party_id === partyId)
  return mine.find((l) => l.status === 'active' || l.status === 'invited') ?? mine[0]
}
