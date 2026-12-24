import { Pause, Play, X } from "lucide-react";
import { type ReactNode, useMemo } from "react";
import { Button } from "@/components/ui/button";
import { Slider } from "@/components/ui/slider";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useClock } from "@/hooks/useClock";
import type { StageState } from "@/hooks/useStage";
import type { Clock } from "@/lib/clock";
import type { Axis, Version } from "@/lib/types";
import { assemblyBox, layoutOf, printBox } from "@/scene/layout";

const AXES: Axis[] = ["x", "y", "z"];
const LAYER_MM = 0.2;
const STEP = 0.001;

function Bar({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div
      role="group"
      aria-label={label}
      className="flex h-11 w-full max-w-md items-center gap-3 rounded-2xl bg-card px-2 text-[13px] text-muted-foreground shadow-panel"
    >
      {children}
    </div>
  );
}

function PlayButton({ clock, label }: { clock: Clock; label: string }) {
  const { playing } = useClock(clock);
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      className="text-foreground"
      aria-label={playing ? "Pause" : label}
      onClick={clock.toggle}
    >
      {playing ? <Pause className="fill-current" /> : <Play className="fill-current" />}
    </Button>
  );
}

/** Moves the parts and pulls them apart. */
export function AssemblyBar({ stage }: { stage: StageState }) {
  const { assembly, motion, apart, refit } = stage;
  const time = useClock(motion).value;
  const distance = useClock(apart).value;
  if (!assembly) return null;
  const moves = assembly.frames > 1;
  if (!moves && assembly.parts.length < 2) return null;
  return (
    <Bar label="Assembly">
      {moves ? (
        <div className="flex min-w-0 flex-3 items-center gap-1.5 pr-1">
          <PlayButton clock={motion} label="Play the motion" />
          <Slider
            aria-label="Position in the motion"
            value={time}
            max={1}
            step={STEP}
            onValueChange={motion.set}
          />
        </div>
      ) : null}
      {assembly.parts.length > 1 ? (
        <div className="flex min-w-0 flex-2 items-center gap-1 pl-2">
          <span>Explode</span>
          <Slider
            aria-label="Pull the parts apart"
            value={distance}
            max={1}
            step={STEP}
            onValueChange={apart.set}
            onValueCommit={refit}
          />
        </div>
      ) : null}
    </Bar>
  );
}

/** Moves the plane that cuts the part open. */
export function SectionBar({ stage, versions }: { stage: StageState; versions: Version[] }) {
  const { axis, cut, assembly, assembled } = stage;
  const at = useClock(cut).value;
  const box = useMemo(
    () =>
      assembly && assembled ? assemblyBox(assembly, layoutOf(assembly), 0) : printBox(versions),
    [assembled, assembly, versions],
  );
  if (!axis) return null;
  const place = at * (box.max[axis] - box.min[axis]);
  const layered = axis === "z" && !assembled;
  return (
    <Bar label="Section">
      <ToggleGroup
        aria-label="Cut across"
        size="sm"
        spacing={0}
        value={[axis]}
        onValueChange={([value]) => value && stage.setAxis(value as Axis)}
      >
        {AXES.map((name) => (
          <ToggleGroupItem
            key={name}
            value={name}
            aria-label={`Cut across ${name.toUpperCase()}`}
            className="rounded-lg! uppercase"
          >
            {name}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      <Slider
        aria-label="Position of the cut"
        value={at}
        max={1}
        step={STEP}
        onValueChange={cut.set}
      />
      <span
        className="shrink-0 text-right text-foreground tabular-nums"
        title={layered ? `With ${LAYER_MM} mm layers` : undefined}
        style={{ minWidth: layered ? "8.5rem" : "4rem" }}
      >
        {place.toFixed(1)} mm
        {layered ? (
          <span className="pl-2 text-muted-foreground">Layer {Math.round(place / LAYER_MM)}</span>
        ) : null}
      </span>
      <div className="flex">
        <PlayButton clock={cut} label="Move through the part" />
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Close the section"
          onClick={() => stage.setAxis(null)}
        >
          <X />
        </Button>
      </div>
    </Bar>
  );
}
