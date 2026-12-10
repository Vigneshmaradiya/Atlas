import { useMutation, useQuery } from '@tanstack/react-query'
import { Sparkles } from 'lucide-react'
import { useState } from 'react'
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
  const ask = useMutation({ mutationFn: () => ok(api.POST('/ai/ask', { body: { question } })) })
  if (!can('ai.use') || !status.data?.available) return null
  return (
    <>
      <Button variant="ghost" size="icon" onClick={() => setOpen(true)} aria-label="Ask Atlas"><Sparkles className="size-[1.125rem]" aria-hidden /></Button>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="sm:max-w-xl">
          <DialogTitle>Ask Atlas</DialogTitle>
          <DialogDescription>Answers use only what you are allowed to see and can be wrong. Check anything important. Nothing is changed.</DialogDescription>
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); if (question.trim()) ask.mutate() }}>
            <Input aria-label="Your question" value={question} maxLength={2000} onChange={(e) => setQuestion(e.target.value)} placeholder="Which products are low on stock?" />
            <Button type="submit" disabled={ask.isPending}>{ask.isPending ? 'Asking' : 'Ask'}</Button>
          </form>
          {ask.error && <MessageStrip tone="error">{ask.error.message}</MessageStrip>}
          {ask.data && (
            <div className="space-y-3" aria-live="polite">
              {/* Plain text only: model output is never rendered as HTML or links. */}
              <p className="whitespace-pre-wrap text-sm">{ask.data.answer}</p>
              {ask.data.tool_calls.length > 0 && (
                <p className="text-xs text-muted-foreground">Looked up: {ask.data.tool_calls.map((c) => c.tool + (c.ok ? '' : ' (refused)')).join(', ')}</p>
              )}
            </div>
          )}
        </DialogContent>
      </Dialog>
    </>
  )
}
