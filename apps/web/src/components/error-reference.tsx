import { useState } from 'react'
import { Button } from '@/components/ui/button'

/** "Reference: <request id>" with a Copy button: what a person quotes when asking for help with a server error. Nothing without an id. */
export function ErrorReference({ id, className }: { id?: string; className?: string }) {
  const [copied, setCopied] = useState<'' | 'ok' | 'manual'>('')
  if (!id) return null
  // The clipboard API exists only on https and localhost; on plain http the id is selectable (one click) instead.
  const copy = async () => {
    try { await navigator.clipboard.writeText(id); setCopied('ok') } catch { setCopied('manual') }
  }
  return (
    <p className={className ?? 'mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground'}>
      <span>Reference: <code className="select-all rounded bg-muted px-1.5 py-0.5 font-mono text-foreground">{id}</code></span>
      <Button type="button" variant="outline" size="sm" onClick={() => void copy()}>{copied === 'ok' ? 'Copied' : copied === 'manual' ? 'Select it and copy' : 'Copy'}<span className="sr-only"> reference</span></Button>
    </p>
  )
}
