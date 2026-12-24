import { type PointerEvent, useEffect, useRef, useState } from "react";
import { Input } from "@/components/ui/input";
import { mm } from "@/lib/format";
import { cn } from "@/lib/utils";

type Props = {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  unit: string;
  disabled?: boolean;
  onCommit: (value: number) => void;
};

/** Pixels the pointer travels for one step. */
const DRAG_PX = 6;

/** Applies on Enter or blur, so typing "120" never builds a 1 mm and a 12 mm part first. */
export function NumberField({ label, value, min, max, step, unit, disabled, onCommit }: Props) {
  const [text, setText] = useState(mm(value));
  useEffect(() => setText(mm(value)), [value]);

  const parsed = Number(text.replace(",", "."));
  const valid = text.trim() !== "" && Number.isFinite(parsed) && parsed >= min && parsed <= max;

  function commit(next: number) {
    const rounded = Math.round(next * 100) / 100;
    if (Math.abs(rounded - value) > 1e-6) onCommit(rounded);
  }

  const drag = useRef<{ x: number; from: number; now: number } | null>(null);
  const scrub = {
    onPointerDown: (e: PointerEvent<HTMLSpanElement>) => {
      if (disabled || !valid) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      drag.current = { x: e.clientX, from: parsed, now: parsed };
    },
    onPointerMove: (e: PointerEvent<HTMLSpanElement>) => {
      if (!drag.current) return;
      const steps = Math.trunc((e.clientX - drag.current.x) / DRAG_PX);
      drag.current.now = Math.min(max, Math.max(min, drag.current.from + steps * step));
      setText(mm(drag.current.now));
    },
    onPointerUp: () => {
      if (drag.current) commit(drag.current.now);
      drag.current = null;
    },
    onPointerCancel: () => {
      drag.current = null;
      setText(mm(value));
    },
  };

  return (
    <label className="grid min-h-9 grid-cols-[1fr_auto] items-center gap-x-3 text-[13px]">
      <span
        className={cn(
          "touch-none py-0.5 leading-snug text-muted-foreground",
          !disabled && "cursor-ew-resize hover:text-foreground",
        )}
        title={disabled ? undefined : "Drag to change"}
        {...scrub}
      >
        {label}
      </span>
      <span className="relative">
        <Input
          type="text"
          inputMode="decimal"
          value={text}
          disabled={disabled}
          aria-invalid={!valid}
          className={cn("h-8 w-24 text-right tabular-nums md:text-[13px]", unit && "pr-8")}
          onChange={(e) => setText(e.target.value)}
          onFocus={(e) => e.currentTarget.select()}
          onBlur={() => (valid ? commit(parsed) : setText(mm(value)))}
          onKeyDown={(e) => {
            if (e.key === "Enter" && valid) commit(parsed);
            if (e.key === "Escape") {
              e.stopPropagation();
              setText(mm(value));
            }
            if ((e.key === "ArrowUp" || e.key === "ArrowDown") && valid) {
              e.preventDefault();
              const next = parsed + (e.key === "ArrowUp" ? step : -step);
              setText(mm(Math.min(max, Math.max(min, next))));
            }
          }}
        />
        {unit ? (
          <span className="pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs text-muted-foreground">
            {unit}
          </span>
        ) : null}
      </span>
      {valid ? null : (
        <span className="col-span-2 pb-1.5 text-right text-xs text-destructive" role="alert">
          Enter {mm(min)} to {mm(max)}
        </span>
      )}
    </label>
  );
}
