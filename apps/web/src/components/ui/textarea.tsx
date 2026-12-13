import * as React from "react"
import { cn } from "cn"
import { useFieldId } from "@/components/field-context"

function Textarea({ className, id, ...props }: React.ComponentProps<"textarea">) {
  const fieldId = useFieldId(id)
  return (
    <textarea
      id={fieldId}
      data-slot="textarea"
      className={cn(
        "flex field-sizing-content min-h-24 w-full rounded-card border border-input/60 bg-field px-5 py-3 text-sm shadow-field transition-[color,background-color,border-color,box-shadow] outline-none placeholder:text-muted-foreground hover:border-input focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/25 disabled:cursor-not-allowed disabled:opacity-55 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20",
        className
      )}
      {...props}
    />
  )
}

export { Textarea }
