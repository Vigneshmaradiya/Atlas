import { useQuery } from '@tanstack/react-query'
import { CornerDownLeft, Sparkles } from 'lucide-react'
import { useState } from 'react'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { useMe } from '@/shell/me'

/**
 * Home's "Ask Atlas" composer (a dark pill-card, ADR 0063). It hands the question to the existing assistant dialog (AskAtlas), so the
 * same permission and AI-on rules apply. Without them it stays visible but disabled and says why; the fuller chat comes later.
 */
export function AskComposer() {
  const { can } = useMe()
  const [q, setQ] = useState('')
  const status = useQuery({ queryKey: ['ai-status'], enabled: can('ai.use'), queryFn: () => ok(api.GET('/ai/status')) })
  const reason = !can('ai.use') ? 'Your role does not include the assistant.' : status.isPending ? 'Checking whether the assistant is on.' : !status.data?.available ? 'The assistant is switched off for this organisation. An administrator can turn it on in the AI settings.' : null
  const submit = () => { if (!reason && q.trim()) { window.dispatchEvent(new CustomEvent('atlas:ask', { detail: q })); setQ('') } }
  return (
    <section aria-label="Ask Atlas" className="rounded-panel bg-[#191816] p-4 text-[#f6f7f5] shadow-float ring-1 ring-white/10 sm:p-5">
      <form onSubmit={(e) => { e.preventDefault(); submit() }} className="flex items-center gap-3">
        <Sparkles className="size-5 shrink-0 text-[#ff7e16]" aria-hidden />
        <input aria-label="Ask Atlas" aria-describedby={reason ? 'ask-reason' : undefined} disabled={!!reason} value={q} maxLength={2000} onChange={(e) => setQ(e.target.value)}
          placeholder="Ask about your business" className="min-w-0 flex-1 bg-transparent text-base outline-none placeholder:text-[#b3ada3] disabled:cursor-not-allowed focus-visible:underline focus-visible:decoration-white/40 focus-visible:underline-offset-8" />
        <button type="submit" disabled={!!reason || !q.trim()} aria-label="Send question" className="grid size-10 shrink-0 place-items-center rounded-full bg-[#f6f7f5] text-[#191816] transition-opacity outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-white disabled:opacity-40"><CornerDownLeft className="size-4" aria-hidden /></button>
      </form>
      {reason && <p id="ask-reason" className="mt-3 text-sm text-[#b3ada3]">{reason}</p>}
    </section>
  )
}
