import { Children, cloneElement, createContext, isValidElement, useContext, useEffect, useId, useRef, useState, type FormEvent, type ReactElement, type ReactNode } from 'react'
import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle } from '@/components/ui/alert-dialog'
import { ApiFailure, plainMessage, referenceOf } from '@/api/call'
import { ErrorReference } from '@/components/error-reference'
import { MessageStrip } from '@/components/page'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { FieldIdContext } from '@/components/field-context'
import { Label } from '@/components/ui/label'
import { controlFor } from '@/lib/field-errors'
import { cn } from '@/lib/utils'

/** Messages for the controls of the enclosing FormDialog that failed their native checks, keyed by control id. */
const FieldErrors = createContext<Record<string, string>>({})

/**
 * THE field layout: a small muted label ABOVE the control (6px gap), the control, then an error and a hint below. Without `htmlFor` the field
 * makes an id and hands it to the control inside it (inputs, selects, currency boxes), so the label always names its control.
 * A failed check shows under the control. Never put a label beside or touching a control, and never leave a control without one.
 */
export function Field({ label, htmlFor, hint, children, className }: { label: string; htmlFor?: string; hint?: ReactNode; children: ReactNode; className?: string }) {
  const auto = useId()
  const id = htmlFor ?? auto
  const error = useContext(FieldErrors)[id]
  const only = Children.count(children) === 1 && isValidElement(children) ? (children as ReactElement<Record<string, unknown>>) : null
  return (
    <div className={cn('flex min-w-0 flex-col gap-1.5', className)}>
      <Label htmlFor={id}>{label}</Label>
      <FieldIdContext.Provider value={htmlFor ? undefined : id}>
        {error && only ? cloneElement(only, { 'aria-invalid': true, 'aria-describedby': `${id}-error` }) : children}
      </FieldIdContext.Provider>
      {error && <p id={`${id}-error`} className="text-xs text-destructive">{error}</p>}
      {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  )
}

/** The create/edit form every list page uses: a dialog with a title, fields, a visible server error and one primary action. */
export function FormDialog({ title, description, open, onOpenChange, onSubmit, pending, error, submitLabel, disabled, wide, children }: {
  title: string
  description?: string
  open: boolean
  onOpenChange: (open: boolean) => void
  onSubmit: () => void
  pending?: boolean
  error?: Error | null
  submitLabel: string
  disabled?: boolean
  /** For forms with a long body, such as a permission list. */
  wide?: boolean
  children: ReactNode
}) {
  const [errors, setErrors] = useState<Record<string, string>>({})
  const [labels, setLabels] = useState<Record<string, string>>({}) // field id -> its label, for the summary of several errors
  // Typing something and then closing the dialog (Cancel, Esc, a click outside) asks first, so work is not lost by accident.
  const [dirty, setDirty] = useState(false)
  const [asking, setAsking] = useState(false)
  // A dialog that opens again starts clean. Done while rendering (React's way to reset state when an input changes).
  const [wasOpen, setWasOpen] = useState(open)
  if (open !== wasOpen) { setWasOpen(open); if (open) { setDirty(false); setErrors({}) } }
  // A 422 that names its field (`error.field`) marks that control, like a browser check would; any other error stays in the line above the buttons.
  const formRef = useRef<HTMLFormElement>(null)
  const [onField, setOnField] = useState<Error | null | undefined>()
  useEffect(() => { // also when the dialog opens again with the error still there
    const el = open && error instanceof ApiFailure && formRef.current ? controlFor(formRef.current, error.field) : null
    if (!el || !el.id) { setOnField(undefined); return }
    setErrors({ [el.id]: plainMessage(error!) })
    setLabels({ [el.id]: formRef.current?.querySelector(`label[for="${el.id}"]`)?.textContent ?? el.id })
    setOnField(error)
    el.focus()
  }, [error, open])
  const sending = useRef(false)
  const sawPending = useRef(false)
  useEffect(() => {
    if (pending) sawPending.current = true
    else if (sawPending.current) { sawPending.current = false; sending.current = false }
    if (error) sending.current = false // the answer came (and was an error): a retry is fine
  }, [pending, error])
  const close = (next: boolean) => { if (!next && dirty && !pending) setAsking(true); else onOpenChange(next) }
  // Checks the browser's own rules (required, email, length) ourselves, so the message sits under the field in our style.
  const submit = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    const bad = Array.from(e.currentTarget.elements).filter((el): el is HTMLInputElement => 'validity' in el && 'id' in el && !(el as HTMLInputElement).validity.valid && !!(el as HTMLInputElement).id)
    setErrors(Object.fromEntries(bad.map((el) => [el.id, el.validationMessage])))
    setLabels(Object.fromEntries(bad.map((el) => [el.id, e.currentTarget.querySelector(`label[for="${el.id}"]`)?.textContent ?? el.id])))
    if (bad.length) bad[0].focus()
    else if (!pending && !sending.current) {
      // `pending` only shows a moment after the click (the mutation reports in a later tick), so a double click needs this lock too. It opens
      // when the send finishes (pending goes true, then false); a form that never reports pending is unlocked after a second.
      sending.current = true
      setTimeout(() => { sending.current = false }, 1000)
      onSubmit()
    }
  }
  const clear = (e: FormEvent) => { setDirty(true); const id = (e.target as HTMLElement).id; if (id && errors[id]) setErrors((prev) => { const next = { ...prev }; delete next[id]; return next }) }
  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogContent className={wide ? "sm:max-w-3xl" : "sm:max-w-xl"}>
        <form ref={formRef} noValidate onSubmit={submit} onInput={clear} className="space-y-5">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            {description && <DialogDescription>{description}</DialogDescription>}
          </DialogHeader>
          <FieldErrors.Provider value={errors}><div className="space-y-5">{children}</div></FieldErrors.Provider>
          {Object.keys(errors).length > 1 && (
            <MessageStrip tone="error" title={`${Object.keys(errors).length} fields need attention`}>
              <ul className="mt-1 space-y-0.5">
                {Object.entries(errors).map(([id, msg]) => (
                  <li key={id}><button type="button" className="text-left underline underline-offset-2 hover:no-underline" onClick={() => document.getElementById(id)?.focus()}>{labels[id] ?? id}</button>: {msg}</li>
                ))}
              </ul>
            </MessageStrip>
          )}
          {error && onField !== error && (
            <div role="alert" className="text-sm text-destructive">
              <p>{plainMessage(error)}</p>
              <ErrorReference id={referenceOf(error)} />
            </div>
          )}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => close(false)}>Cancel</Button>
            <Button type="submit" disabled={pending || disabled}>{submitLabel}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Discard your changes?</AlertDialogTitle>
            <AlertDialogDescription>What you entered in this form has not been saved.</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep editing</AlertDialogCancel>
            <AlertDialogAction onClick={() => { setAsking(false); onOpenChange(false) }}>Discard</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </Dialog>
  )
}

/** Fields in fixed columns. Labels line up on one row; a hint or an error under one field never moves its neighbours. */
export function FormGrid({ cols = 2, children, className }: { cols?: 1 | 2 | 3; children: ReactNode; className?: string }) {
  return <div className={cn('grid items-start gap-x-4 gap-y-5', cols === 2 && 'sm:grid-cols-2', cols === 3 && 'sm:grid-cols-3', className)}>{children}</div>
}
