import { useId, useRef, useState, type ReactNode } from 'react'
import '@/landing.css'
import './auth.css'
import { LogoMark } from '@/shell/Logo'
import { UnreachableBanner } from '@/shell/UnreachableBanner'

/** The frame of every signed-out page: the Atlas mark, then one card. */
export function AuthShell({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="landing auth">
      <UnreachableBanner />
      <header className="container nav">
        <a className="mark" href="/"><LogoMark />Atlas</a>
      </header>
      <main className="auth-main">
        <section className="auth-card" aria-labelledby="auth-title">
          <h1 id="auth-title">{title}</h1>
          {children}
        </section>
      </main>
    </div>
  )
}

/** A labelled text field. `describedBy` points at an error or hint element. */
export function Field({ label, describedBy, invalid, ...props }: { label: string; describedBy?: string; invalid?: boolean } & React.InputHTMLAttributes<HTMLInputElement>) {
  const id = useId()
  return (
    <div className="auth-field">
      <label htmlFor={id}>{label}</label>
      <input id={id} className="auth-input" autoCapitalize="off" spellCheck={false} aria-describedby={describedBy} aria-invalid={invalid || undefined} {...props} />
    </div>
  )
}

/** A password field with a show/hide button. The button is named "Show password" so the field itself is "Password". */
/** Passwords carry no spaces: typed or pasted whitespace is dropped before the form sees it. */
export const stripSpaces = (e: React.ChangeEvent<HTMLInputElement>) => { e.target.value = e.target.value.replace(/\s/g, '') }

export function PasswordField({ label, describedBy, invalid, onChange, ...props }: { label: string; describedBy?: string; invalid?: boolean } & React.InputHTMLAttributes<HTMLInputElement>) {
  const id = useId()
  const [shown, setShown] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  return (
    <div className="auth-field">
      <label htmlFor={id}>{label}</label>
      <div className="auth-pw">
        <input ref={input} id={id} className="auth-input" type={shown ? 'text' : 'password'} aria-describedby={describedBy} aria-invalid={invalid || undefined} {...props}
          onKeyDown={(e) => { if (e.key === ' ') e.preventDefault() }} onChange={(e) => { stripSpaces(e); onChange?.(e) }} />
        <button type="button" className="auth-toggle" aria-pressed={shown} aria-label={shown ? `Hide ${label.toLowerCase()}` : `Show ${label.toLowerCase()}`} onClick={() => { setShown((s) => !s); input.current?.focus() }}
          // Enter on the toggle submits the form like Enter in the field (Space still toggles).
          onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); input.current?.form?.requestSubmit() } }}>
          {shown ? 'Hide' : 'Show'}
        </button>
      </div>
    </div>
  )
}

export const POLICY_HINT = 'At least 10 characters, no spaces. Do not use your email address or name.'
