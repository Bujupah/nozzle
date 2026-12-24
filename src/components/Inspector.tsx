import { Check, ChevronDown, Download, FolderOpen, TriangleAlert, Wrench } from "lucide-react";
import type { ReactNode } from "react";
import { BedMenu } from "@/components/BedMenu";
import { ColorField } from "@/components/ColorField";
import { NumberField } from "@/components/NumberField";
import { PartList } from "@/components/PartList";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import type { StageState } from "@/hooks/useStage";
import { revealPath } from "@/lib/backend";
import { dimensions, measured, plaWeight, volume } from "@/lib/format";
import { REVEAL_LABEL } from "@/lib/platform";
import type { Bed, ColorParam, ExportFormat, Param, Version } from "@/lib/types";
import { cn } from "@/lib/utils";

export type ExportState =
  | { status: "idle" }
  | { status: "saving" }
  | { status: "saved"; path: string }
  | { status: "failed"; message: string };

type Props = {
  version: Version;
  stage: StageState;
  bed: Bed;
  onBed: (bed: Bed) => void;
  busy: boolean;
  exported: ExportState;
  agentName: string | null;
  onAsk: (text: string) => void;
  onParam: (param: Param, value: number) => void;
  onColor: (color: ColorParam, value: string) => void;
  onFix: (label: string) => void;
  onExport: (format: ExportFormat) => void;
};

export function Inspector(props: Props) {
  const { version, stage, bed, busy, exported, agentName } = props;
  const { onBed, onAsk, onParam, onColor, onFix, onExport } = props;
  const { report, critique, params, colors, assembly } = version;
  // The report was measured against the bed set at build time, which may have changed since.
  const { size } = report.bounds;
  const fits = size.x <= bed.x && size.y <= bed.y && size.z <= bed.z;
  const issues = critique.issues.filter((i) => i.code !== "exceeds_bed" || !fits);

  return (
    <aside className="flex w-70 shrink-0 flex-col rounded-2xl bg-card shadow-panel" aria-label="Part details">
      <div className="min-h-0 flex-1 overflow-y-auto">
        <Section title="Sizes">
          {params.length === 0 ? (
            <p className="text-[13px] text-muted-foreground">
              This part has no sizes to adjust. Describe the change instead.
            </p>
          ) : null}
          {params.map((param) => (
            <NumberField
              key={`${version.attempt}-${param.key}`}
              label={param.label}
              value={param.value}
              min={param.min}
              max={param.max}
              step={param.step}
              unit={param.unit}
              disabled={busy}
              onCommit={(value) => onParam(param, value)}
            />
          ))}
        </Section>

        {colors.length > 0 ? (
          <Section title="Colors">
            <div className="flex flex-col">
              {colors.map((color) => (
                <ColorField
                  key={color.key}
                  label={color.label}
                  value={color.value}
                  disabled={busy}
                  onCommit={(value) => onColor(color, value)}
                />
              ))}
            </div>
          </Section>
        ) : null}

        {assembly ? (
          <Section title="Parts">
            <PartList
              assembly={assembly}
              stage={stage}
              busy={busy}
              agentName={agentName}
              onAsk={onAsk}
            />
          </Section>
        ) : null}

        <Section title="Before you print">
          <dl className="flex flex-col">
            <Fact label="Bed" warn={!fits}>
              <BedMenu bed={bed} className="-mr-2" onChange={onBed} />
            </Fact>
            <Fact label={version.spec?.lid === true ? "Overall with lid" : "Overall"}>{dimensions(size)}</Fact>
            <Fact label="Volume">{volume(report.volume_mm3)}</Fact>
            <Fact label="Solid PLA">{plaWeight(report.volume_mm3)}</Fact>
            <Fact label="Thinnest wall" warn={hasIssue(version, "thin")}>
              {measured(report.min_wall_mm)}
            </Fact>
            <Fact label="Watertight" ok={report.manifold} warn={!report.manifold}>
              {report.manifold ? "Yes" : "No"}
            </Fact>
            <Fact label="Tips over at">{tipping(report.tips_at_deg)}</Fact>
            <Fact label="Supports" ok={!hasIssue(version, "overhang")} warn={hasIssue(version, "overhang")}>
              {hasIssue(version, "overhang") ? "Needed" : "Not needed"}
            </Fact>
          </dl>
          {issues.map((issue, i) => (
            <div
              key={issue.code}
              className="mt-2 flex flex-col items-start gap-2 rounded-xl bg-warning-soft p-3 text-[13px] leading-snug"
            >
              <p>{issue.message}</p>
              {issue.fix && issues.findIndex((other) => other.fix === issue.fix) === i ? (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  className="h-auto min-h-7 py-1 text-left whitespace-normal"
                  onClick={() => onFix(issue.fix ?? "")}
                >
                  <Wrench data-icon="inline-start" />
                  {issue.fix}
                </Button>
              ) : null}
              {!issue.fix && agentName ? (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => onAsk(`Fix this print problem: ${issue.message}`)}
                >
                  <Wrench data-icon="inline-start" />
                  Ask {agentName} to fix it
                </Button>
              ) : null}
            </div>
          ))}
        </Section>
      </div>

      <div className="flex flex-col gap-2 p-3 pt-2">
        <ExportNote state={exported} />
        <div className="flex gap-px">
          <Button
            size="lg"
            className="flex-1 rounded-r-none"
            disabled={busy || exported.status === "saving"}
            onClick={() => onExport("3mf")}
          >
            <Download data-icon="inline-start" />
            Export 3MF
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger
              render={<Button size="icon-lg" className="rounded-l-none" aria-label="More formats" />}
              disabled={busy || exported.status === "saving"}
            >
              <ChevronDown />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" side="top" className="w-36">
              <DropdownMenuItem onClick={() => onExport("stl")}>Export STL</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>
    </aside>
  );
}

function ExportNote({ state }: { state: ExportState }) {
  switch (state.status) {
    case "idle":
    case "saving":
      return null;
    case "saved":
      return (
        <div className="flex items-center justify-between gap-2 text-[13px]" role="status">
          <span className="min-w-0 truncate" title={state.path}>
            Saved {state.path.split(/[\\/]/).pop()}
          </span>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label={REVEAL_LABEL}
            title={REVEAL_LABEL}
            onClick={() => void revealPath(state.path)}
          >
            <FolderOpen />
          </Button>
        </div>
      );
    case "failed":
      return (
        <p className="text-[13px] leading-snug text-destructive" role="alert">
          {state.message}
        </p>
      );
    default: {
      const unhandled: never = state;
      return unhandled;
    }
  }
}

/** Missing in parts that were saved before it was measured. */
function tipping(degrees: number | undefined): string {
  return degrees === undefined ? "Unknown" : `${Math.round(degrees)}°`;
}

function hasIssue(version: Version, code: string): boolean {
  return version.critique.issues.some((i) => i.code.startsWith(code));
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="px-4 pt-4 pb-2">
      <h2 className="mb-1.5 text-sm font-semibold">{title}</h2>
      {children}
    </section>
  );
}

function Fact({
  label,
  ok,
  warn,
  children,
}: {
  label: string;
  ok?: boolean;
  warn?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex h-7 items-center justify-between gap-3 text-[13px]">
      <dt className="shrink-0 text-muted-foreground">{label}</dt>
      <dd className={cn("flex items-center gap-1 whitespace-nowrap tabular-nums", warn && "text-warning")}>
        {warn ? <TriangleAlert className="size-3.5" /> : null}
        {ok ? <Check className="size-4 text-primary" /> : null}
        {children}
      </dd>
    </div>
  );
}
