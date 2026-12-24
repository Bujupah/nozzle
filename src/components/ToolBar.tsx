import { Blocks, Crosshair, Layers, Printer, Ruler, SquareSplitHorizontal } from "lucide-react";
import type { ReactNode } from "react";
import { Toggle } from "@/components/ui/toggle";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tip } from "@/components/ui/tooltip";
import type { StageState } from "@/hooks/useStage";

/** Ways to look into the part. The labels give way to icons in a narrow window. */
export function ToolBar({ stage }: { stage: StageState }) {
  const { assembly, assembled, compared, overhang, axis, measuring, pointing } = stage;
  return (
    <div className="flex w-fit items-center gap-0.5 rounded-2xl bg-card p-1 text-muted-foreground shadow-panel">
      {assembly && !compared ? (
        <ToggleGroup
          aria-label="Arrangement"
          size="sm"
          spacing={0}
          className="mr-1 rounded-xl! bg-muted p-0.5"
          value={[assembled ? "assembled" : "print"]}
          onValueChange={([value]) => value && stage.setAssembled(value === "assembled")}
        >
          <Arrangement value="print" icon={<Printer />} label="Print layout" />
          <Arrangement value="assembled" icon={<Blocks />} label="Assembled" />
        </ToggleGroup>
      ) : null}
      {assembled ? null : (
        <Tool
          label="Overhangs"
          hint="Color the surfaces that need support"
          shortcut="o"
          icon={<Layers />}
          on={overhang}
          onChange={stage.setOverhang}
        />
      )}
      <Tool
        label="Section"
        hint="Cut the part open to see inside"
        shortcut="x"
        icon={<SquareSplitHorizontal />}
        on={axis !== null}
        onChange={(on) => stage.setAxis(on ? "y" : null)}
      />
      <Tool
        label="Measure"
        hint="Measure between two points"
        shortcut="m"
        icon={<Ruler />}
        on={measuring}
        onChange={stage.setMeasuring}
      />
      <Tool
        label="Point"
        hint="Point at a surface, a part, or an area"
        shortcut="s"
        icon={<Crosshair />}
        on={pointing}
        onChange={stage.setPointing}
      />
    </div>
  );
}

function Label({ children }: { children: ReactNode }) {
  return <span className="@max-2xl/stage:sr-only">{children}</span>;
}

function Arrangement({ value, icon, label }: { value: string; icon: ReactNode; label: string }) {
  return (
    <ToggleGroupItem
      value={value}
      title={label}
      className="h-7 rounded-[10px]! aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-[0_1px_2px_rgb(9_60_45/0.18)]"
    >
      {icon}
      <Label>{label}</Label>
    </ToggleGroupItem>
  );
}

function Tool({
  label,
  hint,
  shortcut,
  icon,
  on,
  onChange,
}: {
  label: string;
  hint: string;
  shortcut: string;
  icon: ReactNode;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <Tip label={hint} shortcut={shortcut}>
      <Toggle
        size="sm"
        pressed={on}
        onPressedChange={onChange}
        className="h-8 rounded-xl"
      >
        {icon}
        <Label>{label}</Label>
      </Toggle>
    </Tip>
  );
}
