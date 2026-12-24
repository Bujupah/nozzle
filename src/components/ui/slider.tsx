import * as React from "react"
import * as SliderPrimitive from "@ui-sdk/react/slider"
import { cn } from "cn"

function Slider({
  className,
  "aria-label": label,
  ...props
}: React.ComponentProps<typeof SliderPrimitive.Slider<number>>) {
  return (
    <SliderPrimitive.Slider<number> className={cn("w-full", className)} {...props}>
      <SliderPrimitive.SliderControl className="flex h-7 w-full cursor-pointer touch-none items-center px-2 select-none">
        <SliderPrimitive.SliderTrack className="relative h-1.5 w-full rounded-full bg-input">
          <SliderPrimitive.SliderIndicator className="absolute h-full rounded-full bg-primary" />
          <SliderPrimitive.SliderThumb
            aria-label={label}
            className="absolute size-4 rounded-full bg-white shadow-[0_1px_3px_rgb(9_60_45/0.35)] ring-1 ring-foreground/10 outline-none after:absolute after:-inset-2 has-focus-visible:ring-3 has-focus-visible:ring-ring/50"
          />
        </SliderPrimitive.SliderTrack>
      </SliderPrimitive.SliderControl>
    </SliderPrimitive.Slider>
  )
}

export { Slider }
