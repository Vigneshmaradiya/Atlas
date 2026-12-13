import * as React from "react"
import { Input as InputPrimitive } from "@base-ui/react/input"
import { cn } from "cn"
import { useFieldId } from "@/components/field-context"

/** Shared look of every text-like control (input, select trigger, currency box): a 44px pill with a soft inner shadow. */
export const fieldClass =
  "h-(--control-md) w-full min-w-0 rounded-pill border border-input/60 bg-field px-5 text-sm text-foreground shadow-field transition-[color,background-color,border-color,box-shadow] outline-none placeholder:text-muted-foreground hover:border-input focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/25 disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-55 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20"

function Input({ className, type, id, ...props }: React.ComponentProps<"input">) {
  const fieldId = useFieldId(id)
  return (
    <InputPrimitive
      type={type}
      id={fieldId}
      data-slot="input"
      className={cn(fieldClass, "file:inline-flex file:h-6 file:border-0 file:bg-transparent file:text-sm file:font-medium file:text-foreground", className)}
      {...props}
    />
  )
}

export { Input }
