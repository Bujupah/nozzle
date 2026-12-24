import {
  ColorPicker,
  ColorPickerArea,
  ColorPickerAreaThumb,
  ColorPickerInput,
  ColorPickerSlider,
  ColorPickerSliderThumb,
  ColorPickerSwatch,
  ColorPickerSwatches,
  ColorPickerSwatchItem,
} from "@ui-sdk/react/color-picker";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { sentence } from "@/lib/format";

/** Filament colors that most brands sell. */
const FILAMENTS: Array<[name: string, value: string]> = [
  ["White", "#f4f4f2"],
  ["Light gray", "#a9adb3"],
  ["Dark gray", "#55595f"],
  ["Black", "#232325"],
  ["Brown", "#7a4b2f"],
  ["Beige", "#dcc7a1"],
  ["Red", "#cf2e2e"],
  ["Orange", "#f07b22"],
  ["Yellow", "#f5c927"],
  ["Green", "#2f9e4f"],
  ["Teal", "#149c9c"],
  ["Blue", "#2563c9"],
  ["Purple", "#7547b8"],
  ["Pink", "#e676a5"],
];

const THUMB =
  "absolute size-3.5 rounded-full border-2 border-white bg-(--color-picker-color) shadow-sm outline-none focus-visible:ring-3 focus-visible:ring-ring/60 has-focus-visible:ring-3 has-focus-visible:ring-ring/60";

type Props = {
  label: string;
  value: string;
  disabled?: boolean;
  onCommit: (value: string) => void;
};

/** A color of the part. It is applied on request, because each change makes a version. */
export function ColorField({ label, value, disabled, onCommit }: Props) {
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [open, value]);

  return (
    <ColorPicker aria-label={label} format="hex" value={draft} onValueChange={setDraft}>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          disabled={disabled}
          aria-label={`${label}, ${value}`}
          className="-mx-1.5 flex h-9 w-[calc(100%+0.75rem)] items-center justify-between gap-3 rounded-lg px-1.5 text-left text-[13px] outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-50"
        >
          <span className="truncate text-muted-foreground">{label}</span>
          <span className="flex shrink-0 items-center gap-2">
            {sentence(value)}
            <span
              className="size-6 rounded-full ring-1 ring-foreground/15 ring-inset"
              style={{ background: value }}
            />
          </span>
        </PopoverTrigger>
        <PopoverContent side="left" align="start" className="flex w-60 flex-col gap-3">
          <ColorPickerSwatches aria-label="Filament colors" className="grid grid-cols-7 gap-1.5">
            {FILAMENTS.map(([name, color]) => (
              <ColorPickerSwatchItem
                key={color}
                value={color}
                aria-label={name}
                title={name}
                className="aspect-square rounded-full bg-(--color-picker-color) ring-1 ring-foreground/15 outline-none ring-inset aria-selected:outline-2 aria-selected:outline-offset-2 aria-selected:outline-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
              />
            ))}
          </ColorPickerSwatches>
          <ColorPickerArea className="relative h-28 rounded-md [background:var(--color-area-background)]">
            <ColorPickerAreaThumb className={THUMB} />
          </ColorPickerArea>
          <ColorPickerSlider
            channel="hue"
            className="relative h-3 rounded-full [background:var(--color-slider-background)]"
          >
            <ColorPickerSliderThumb className={THUMB} />
          </ColorPickerSlider>
          <div className="flex items-center gap-2">
            <ColorPickerSwatch className="size-7 shrink-0 rounded-md bg-(--color-picker-color) ring-1 ring-foreground/15 ring-inset" />
            <ColorPickerInput
              aria-label="Color code"
              className="h-8 min-w-0 flex-1 rounded-lg border border-input bg-card px-2 text-[13px] tabular-nums outline-none focus-visible:border-ring"
            />
            <Button
              size="sm"
              disabled={draft === value}
              onClick={() => {
                onCommit(draft);
                setOpen(false);
              }}
            >
              Apply
            </Button>
          </div>
        </PopoverContent>
      </Popover>
    </ColorPicker>
  );
}
