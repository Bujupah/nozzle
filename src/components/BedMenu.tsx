import { Check, ChevronDown } from "lucide-react";
import { NumberField } from "@/components/NumberField";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import type { Bed } from "@/lib/types";

const PRESETS: Array<{ name: string; bed: Bed }> = [
  { name: "Bambu Lab X1, P1, A1", bed: { x: 256, y: 256, z: 256 } },
  { name: "Bambu Lab A1 mini", bed: { x: 180, y: 180, z: 180 } },
  { name: "Prusa MK4", bed: { x: 250, y: 210, z: 220 } },
  { name: "Creality Ender 3", bed: { x: 220, y: 220, z: 250 } },
];

const AXES = [
  ["x", "Width"],
  ["y", "Depth"],
  ["z", "Height"],
] as const;

export function BedMenu({
  bed,
  className,
  onChange,
}: {
  bed: Bed;
  className?: string;
  onChange: (bed: Bed) => void;
}) {
  const active = PRESETS.find((p) => p.bed.x === bed.x && p.bed.y === bed.y && p.bed.z === bed.z);
  return (
    <Popover>
      <PopoverTrigger render={<Button variant="ghost" size="sm" className={className} />}>
        <span className="tabular-nums">
          {bed.x} × {bed.y} × {bed.z} mm
        </span>
        <ChevronDown data-icon="inline-end" />
      </PopoverTrigger>
      <PopoverContent aria-label="Print bed">
        <div className="-mx-1.5 -mt-1.5 mb-2 flex flex-col border-b border-border pb-1.5">
          {PRESETS.map((preset) => (
            <button
              key={preset.name}
              type="button"
              onClick={() => onChange(preset.bed)}
              className="flex h-8 items-center justify-between rounded-lg px-2 text-left text-[13px] outline-none hover:bg-muted focus-visible:bg-muted"
            >
              {preset.name}
              {preset === active ? <Check className="size-3.5" /> : null}
            </button>
          ))}
        </div>
        {AXES.map(([axis, label]) => (
          <NumberField
            key={axis}
            label={label}
            value={bed[axis]}
            min={50}
            max={1000}
            step={10}
            unit="mm"
            onCommit={(value) => onChange({ ...bed, [axis]: value })}
          />
        ))}
      </PopoverContent>
    </Popover>
  );
}
