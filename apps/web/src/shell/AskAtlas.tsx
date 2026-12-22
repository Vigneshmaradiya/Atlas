import { useMutation, useQuery } from '@tanstack/react-query'
import { Sparkles } from 'lucide-react'
import { useEffect, useState } from 'react'
import { ok } from '@/api/call'
import { api } from '@/api/client'
import { MessageStrip } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { useMe } from '@/shell/me'

/** The shell-bar button and dialog for the assistant. Rendered only when the organisation has AI on and the user holds ai.use. */
export function AskAtlas() {
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  const [question, setQuestion] = useState('')
  const status = useQuery({ queryKey: ['ai-status'], enabled: can('ai.use'), queryFn: () => ok(api.GET('/ai/status')) })
  const ask = useMutation({ mutationFn: (q: string) => ok(api.POST('/ai/ask', { body: { question: q } })) })
  // The Home composer (AskComposer) hands its question over here, so there is one assistant and one set of rules.
  useEffect(() => {
    const h = (e: Event) => { const q = String((e as CustomEvent).detail ?? '').trim(); if (q) { setQuestion(q); setOpen(true); ask.mutate(q) } }
    window.addEventListener('atlas:ask', h)
    return () => window.removeEventListener('atlas:ask', h)
  }, [ask])
  if (!can('ai.use') || !status.data?.available) return null
  return (
    <>
      <Button variant="secondary" size="icon" onClick={() => setOpen(true)} aria-label="Ask Atlas"><Sparkles className="size-[1.125rem]" aria-hidden /></Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="sm:max-w-xl">
          <DialogTitle>Ask Atlas</DialogTitle>
          <DialogDescription>Answers use only what you are allowed to see and can be wrong. Check anything important. Nothing is changed.</DialogDescription>
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); if (question.trim()) ask.mutate(question) }}>
            <Input aria-label="Your question" value={question} maxLength={2000} onChange={(e) => setQuestion(e.target.value)} placeholder="Which products are low on stock?" />
            <Button type="submit" disabled={ask.isPending}>{ask.isPending ? 'Asking' : 'Ask'}</Button>
          </form>
          {ask.error && <MessageStrip tone="error">{ask.error.message}</MessageStrip>}
          {ask.data && (
            <div className="space-y-3" aria-live="polite">
              {/* Plain text only: model output is never rendered as HTML or links. */}
              <p className="whitespace-pre-wrap text-sm">{ask.data.answer}</p>
              {ask.data.tool_calls.length > 0 && (
                <div className="text-xs text-muted-foreground">
                  <p className="font-medium">Looked up</p>
                  <ul className="list-disc pl-4">
                    {ask.data.tool_calls.map((c, i) => (
                      <li key={i}>
                        <code>{c.tool}</code>{Object.keys(c.arguments ?? {}).length > 0 && <> <code>{JSON.stringify(c.arguments)}</code></>}
                        {!c.ok && <> (refused{c.error ? `: ${c.error}` : ''})</>}
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
        </DialogContent>
      </Dialog>
    </>
  )
}
