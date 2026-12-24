import * as React from "react"
import * as TooltipPrimitive from "@ui-sdk/react/tooltip"
import { cn } from "cn"

type TipProps = {
  /** What the control does, in a few words. */
  label: React.ReactNode
  shortcut?: string
  side?: React.ComponentProps<typeof TooltipPrimitive.TooltipContent>["side"]
  className?: string
  children: React.ReactElement<{ disabled?: boolean }>
}

/** Explains the control inside it on hover and keyboard focus. */
function Tip({ label, shortcut, side = "bottom", className, children }: TipProps) {
  return (
    <TooltipPrimitive.Tooltip shortcut={shortcut} disabled={children.props.disabled}>
      <TooltipPrimitive.TooltipTrigger render={children} />
      <TooltipPrimitive.TooltipContent
        side={side}
        sideOffset={6}
        className={cn(
          "pointer-events-none z-50 flex max-w-64 origin-(--transform-origin) items-center gap-2 rounded-md bg-foreground px-2 py-1 text-xs text-background duration-100 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95",
          className
        )}
      >
        {label}
        {shortcut ? <TooltipPrimitive.TooltipShortcut className="opacity-60" /> : null}
      </TooltipPrimitive.TooltipContent>
    </TooltipPrimitive.Tooltip>
  )
}

export { Tip }
