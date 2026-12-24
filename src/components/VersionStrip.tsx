import { Columns2 } from "lucide-react";
import { useEffect, useRef } from "react";
import { Toggle } from "@/components/ui/toggle";
import type { Version } from "@/lib/types";
import { cn } from "@/lib/utils";

type Props = {
  versions: Version[];
  selected: number | null;
  /** Versions shown side by side, or null when not comparing. */
  compared: number[] | null;
  onSelect: (attempt: number) => void;
  onCompare: (on: boolean) => void;
  onToggle: (attempt: number) => void;
};

export function VersionStrip({ versions, selected, compared, onSelect, onCompare, onToggle }: Props) {
  const active = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    active.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [selected]);

  return (
    <div className="flex max-w-full items-center gap-1.5 rounded-2xl bg-card p-1.5 shadow-panel">
      <div className="flex min-w-0 gap-1.5 overflow-x-auto" role="group" aria-label="Versions">
        {versions.map((version) => {
          const on = compared
            ? compared.includes(version.attempt)
            : version.attempt === selected;
          return (
            <button
              key={version.attempt}
              ref={version.attempt === selected ? active : undefined}
              type="button"
              aria-pressed={on}
              aria-label={`Version ${version.attempt}`}
              title={version.summary}
              onClick={() => (compared ? onToggle(version.attempt) : onSelect(version.attempt))}
              className={cn(
                "relative size-14 shrink-0 rounded-[10px] bg-plate transition-opacity outline-none focus-visible:inset-ring-3 focus-visible:inset-ring-foreground",
                on ? "inset-ring-3 inset-ring-primary" : "opacity-55 hover:opacity-100",
              )}
            >
              <img src={`data:image/png;base64,${version.thumbnail}`} alt="" className="size-full p-1.5" />
              <span className="absolute right-1 bottom-1 rounded-[5px] bg-card px-1 text-[11px] leading-4 font-medium tabular-nums">
                v{version.attempt}
              </span>
            </button>
          );
        })}
      </div>
      <Toggle
        size="sm"
        pressed={compared !== null}
        onPressedChange={onCompare}
        title="Show versions side by side"
        className="text-muted-foreground"
      >
        <Columns2 data-icon="inline-start" />
        Compare
      </Toggle>
    </div>
  );
}
