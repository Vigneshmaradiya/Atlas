import { Popover } from '@base-ui/react/popover'
import { ChevronDown, CircleHelp, Lightbulb } from 'lucide-react'
import { useId, useState, type ReactNode } from 'react'
import { useAuth } from '@/auth-context'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import type { HelpTopic } from '@/help/types'
import { cn } from '@/lib/utils'

const key = (sub: string) => `atlas-guides-open:${sub}`
const read = (sub: string): Record<string, boolean> => {
  try { return JSON.parse(localStorage.getItem(key(sub)) ?? '{}') as Record<string, boolean> } catch { return {} }
}

/**
 * The card at the top of a page that says what the page is for, how it works, how to set it up and one worked example.
 * Closed until a person opens it; the pages they opened are remembered in this browser, per user and per page (nothing is sent anywhere).
 * Pass `onUseExample` where the page has a form: the button fills the form in without saving it.
 */
export function GuidePanel({ topic, onUseExample, className }: { topic: HelpTopic; onUseExample?: () => void; className?: string }) {
  const sub = useAuth().user?.profile.sub ?? 'anonymous'
  const [collapsed, setCollapsed] = useState(() => !read(sub)[topic.id])
  const id = useId()
  const toggle = () => {
    const next = !collapsed
    setCollapsed(next)
    try { localStorage.setItem(key(sub), JSON.stringify({ ...read(sub), [topic.id]: !next })) } catch { /* blocked: it just starts closed again next time */ }
  }
  return (
    <section aria-label={`Guide: ${topic.title}`} className={cn('rounded-card bg-card shadow-soft ring-1 ring-border/70', className)}>
      <button type="button" aria-expanded={!collapsed} aria-controls={id} onClick={toggle}
        className="flex w-full items-center gap-3 rounded-card px-(--panel-pad) py-3 text-left text-sm font-semibold outline-offset-[-2px] transition-colors hover:bg-muted/50">
        <span className="grid size-8 shrink-0 place-items-center rounded-full bg-info-soft text-info" aria-hidden><Lightbulb className="size-4" /></span>
        <span className="flex-1">Guide: {topic.title}</span>
        <span className="text-xs font-normal text-muted-foreground">{collapsed ? 'Show' : 'Hide'}</span>
        <ChevronDown className={cn('size-4 shrink-0 text-muted-foreground transition-transform', !collapsed && 'rotate-180')} aria-hidden />
      </button>
      <div id={id} hidden={collapsed} className="space-y-3 px-(--panel-pad) pt-1 pb-(--panel-pad)">
        <p className="max-w-3xl text-sm">{topic.purpose}{topic.notBuilt && <> <strong className="font-medium">Not built yet:</strong> {topic.notBuilt}</>}</p>
        <Tabs defaultValue="how">
          <TabsList>
            <TabsTrigger value="how">How it works</TabsTrigger>
            <TabsTrigger value="steps">Set it up</TabsTrigger>
            <TabsTrigger value="example">Example</TabsTrigger>
          </TabsList>
          <TabsContent value="how"><ul className="max-w-3xl list-disc space-y-1 pl-5 text-sm text-muted-foreground">{topic.how.map((h) => <li key={h}>{h}</li>)}</ul></TabsContent>
          <TabsContent value="steps"><ol className="max-w-3xl list-decimal space-y-1 pl-5 text-sm text-muted-foreground">{topic.steps.map((s) => <li key={s}>{s}</li>)}</ol></TabsContent>
          <TabsContent value="example">
            <div className="max-w-3xl space-y-2 text-sm">
              <p><span className="font-medium">{topic.example.title}.</span> <span className="text-muted-foreground">{topic.example.text}</span></p>
              {onUseExample && <Button type="button" variant="outline" size="sm" onClick={onUseExample}>Use this example</Button>}
            </div>
          </TabsContent>
        </Tabs>
      </div>
    </section>
  )
}

/** A small (?) next to a confusing label or a locked control; opens a short explanation. Works with keyboard and screen readers. */
export function HelpHint({ label, children, className }: { label: string; children: ReactNode; className?: string }) {
  return (
    <Popover.Root>
      <Popover.Trigger aria-label={label} className={cn('inline-grid size-5 place-items-center rounded-full text-muted-foreground outline-offset-2 hover:text-foreground', className)}>
        <CircleHelp className="size-4" aria-hidden />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner sideOffset={6} className="isolate z-50">
          <Popover.Popup className="max-w-xs rounded-card border bg-popover px-4 py-3 text-sm text-popover-foreground shadow-float">{children}</Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  )
}

/** The reason a control is locked, written where the control is ("Why can't I change this?"). */
export function WhyLocked({ children, className }: { children: ReactNode; className?: string }) {
  return <p className={cn('text-xs text-muted-foreground', className)}><span className="font-medium">Why is this fixed?</span> {children}</p>
}
