import { Maximize2, Sparkles } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Link } from 'react-router'
import { Button } from '@/components/ui/button'
import { Sheet, SheetContent, SheetDescription, SheetTitle } from '@/components/ui/sheet'
import { askStore } from '@/modules/ask/ask'
import { AskPanel } from '@/modules/ask/AskPanel'
import { useMe } from '@/shell/me'

/** The top-bar button and side drawer for Ask Atlas, on every page. Anyone who can read reports gets it: without an AI model it offers rule-based examples. */
export function AskAtlas() {
  const { can } = useMe()
  const [open, setOpen] = useState(false)
  // The Home composer (AskComposer) hands its question over here: open the drawer and ask it.
  useEffect(() => {
    const h = (e: Event) => { const q = String((e as CustomEvent).detail ?? '').trim(); if (q) { askStore.request(q); setOpen(true) } }
    window.addEventListener('atlas:ask', h)
    return () => window.removeEventListener('atlas:ask', h)
  }, [])
  if (!can('report.read') && !can('ai.use')) return null
  return (
    <>
      <Button variant="secondary" size="icon" onClick={() => setOpen(true)} aria-label="Ask Atlas"><Sparkles className="size-[1.125rem]" aria-hidden /></Button>
      <Sheet open={open} onOpenChange={setOpen}>
        <SheetContent side="right" className="w-full gap-3 p-5 sm:max-w-lg">
          <div className="flex items-center gap-3 pr-12">
            <SheetTitle className="text-lg font-medium">Ask Atlas</SheetTitle>
            <Link to="/ask" onClick={() => setOpen(false)} className="flex items-center gap-1 rounded-pill text-sm text-muted-foreground outline-offset-4 hover:text-foreground"><Maximize2 className="size-3.5" aria-hidden />Open full screen</Link>
          </div>
          <SheetDescription className="sr-only">Ask questions about your data. Nothing is changed.</SheetDescription>
          <AskPanel variant="drawer" />
        </SheetContent>
      </Sheet>
    </>
  )
}
