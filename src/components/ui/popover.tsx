import * as React from "react"
import * as PopoverPrimitive from "@ui-sdk/react/popover"
import { cn } from "cn"

function Popover(props: React.ComponentProps<typeof PopoverPrimitive.Popover>) {
  return <PopoverPrimitive.Popover {...props} />
}

function PopoverTrigger(
  props: React.ComponentProps<typeof PopoverPrimitive.PopoverTrigger>
) {
  return <PopoverPrimitive.PopoverTrigger {...props} />
}

function PopoverContent({
  align = "end",
  sideOffset = 6,
  className,
  ...props
}: React.ComponentProps<typeof PopoverPrimitive.PopoverContent>) {
  return (
    <PopoverPrimitive.PopoverContent
      align={align}
      sideOffset={sideOffset}
      className={cn(
        "z-50 w-64 origin-(--transform-origin) rounded-xl bg-popover p-3 text-sm text-popover-foreground shadow-panel ring-1 ring-foreground/8 duration-100 outline-none data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95",
        className
      )}
      {...props}
    />
  )
}

export { Popover, PopoverContent, PopoverTrigger }
