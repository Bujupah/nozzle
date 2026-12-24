import { ChevronRight, FolderOpen } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { isDesktop, revealPath } from "@/lib/backend";
import { bytes, dimensions, measured, mm, plural, sentence, volume } from "@/lib/format";
import type { StepEvent } from "@/lib/types";
import { REVEAL_LABEL } from "@/lib/platform";
import { cn } from "@/lib/utils";

type Artifact = Extract<StepEvent, { type: "artifact_ready" }>;
type Step = { key: string; title: string; note: string; failed?: boolean; body: ReactNode };

const FILE_NAMES: Record<string, string> = {
  "3mf": "3MF model",
  stl: "STL model",
  scad: "OpenSCAD source",
  spec: "Part description",
  report: "Print check",
  picture: "Preview image",
};

/** The work behind a reply, one expandable row per harness event. */
export function Steps({ events }: { events: StepEvent[] }) {
  const attempts = [...new Set(events.flatMap((e) => ("attempt" in e ? [e.attempt] : [])))];
  if (attempts.length === 0) return null;
  const groups = attempts.map((attempt) => ({
    attempt,
    steps: toSteps(events.filter((e) => "attempt" in e && e.attempt === attempt)),
  }));
  const total = groups.reduce((n, g) => n + g.steps.length, 0);
  if (total === 0) return null;

  return (
    <Collapsible>
      <Row title={plural(total, "step")} />
      <CollapsibleContent>
        <div className="mt-1 flex flex-col gap-2 border-l border-border pl-2.5">
          {groups.map(({ attempt, steps }) => (
            <div key={attempt}>
              {groups.length > 1 ? (
                <p className="px-1 pt-1 pb-0.5 text-xs text-muted-foreground">Version {attempt}</p>
              ) : null}
              {steps.map((step) => (
                <Collapsible key={step.key} defaultOpen={step.failed}>
                  <Row title={step.title} note={step.note} failed={step.failed} />
                  <CollapsibleContent>
                    <div className="mt-1 mb-2 ml-5 rounded-lg bg-muted px-3 py-2 text-xs leading-relaxed">
                      {step.body}
                    </div>
                  </CollapsibleContent>
                </Collapsible>
              ))}
            </div>
          ))}
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}

function Row({ title, note, failed }: { title: string; note?: string; failed?: boolean }) {
  return (
    <CollapsibleTrigger className="group/row flex h-7 w-full items-center gap-1.5 rounded-md px-1 text-left text-[13px] text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50">
      <ChevronRight className="size-3.5 shrink-0 transition-transform duration-150 group-data-[panel-open]/row:rotate-90 group-aria-expanded/row:rotate-90" />
      <span className={cn("shrink-0", failed && "text-destructive")}>{title}</span>
      {note ? <span className="truncate text-xs opacity-85">{note}</span> : null}
    </CollapsibleTrigger>
  );
}

function toSteps(events: StepEvent[]): Step[] {
  const steps = events.flatMap((event, i): Step[] => {
    const key = `${event.type}-${i}`;
    switch (event.type) {
      case "spec_parsed":
        return [
          {
            key,
            title: event.spec ? "Read the request" : "Chose the sizes",
            note: event.spec ? event.summary : plural(event.params.length, "size"),
            body: (
              <Table rows={event.params.map((p) => [p.label, `${mm(p.value)} ${p.unit}`.trim()])} />
            ),
          },
        ];
      case "code_generated":
        return [
          {
            key,
            title: "Wrote the CAD source",
            note: plural(event.source.trimEnd().split("\n").length, "line"),
            body: (
              <pre className="max-h-64 overflow-auto font-mono text-[11px] leading-5">
                {event.source.trimEnd()}
              </pre>
            ),
          },
        ];
      case "compile_ok":
        return [
          {
            key,
            title: "Built the mesh",
            note: `${event.millis} ms`,
            body: plural(event.triangles, "triangle"),
          },
        ];
      case "compile_err":
        return [
          {
            key,
            title: "Could not build the mesh",
            note: "",
            failed: true,
            body: event.message,
          },
        ];
      case "mesh_report":
        return [
          {
            key,
            title: "Measured the part",
            note: dimensions(event.report.bounds.size),
            body: (
              <Table
                rows={[
                  ["Volume", volume(event.report.volume_mm3)],
                  ["Thinnest wall", measured(event.report.side_wall_mm)],
                  ["Thinnest floor", measured(event.report.floor_mm)],
                  ["Overhang", `${Math.round(event.report.overhang_area_mm2)} mm²`],
                  ["Bed contact", `${Math.round(event.report.bed_contact_mm2)} mm²`],
                  ["Open edges", String(event.report.open_edges)],
                ]}
              />
            ),
          },
        ];
      case "assembly_checked":
        return [
          {
            key,
            title: event.moves ? "Simulated the motion" : "Put the parts together",
            note: event.clashes.length
              ? plural(event.clashes.length, "collision")
              : plural(event.parts.length, "part"),
            body: (
              <ul className="flex flex-col gap-1">
                <li>{event.parts.map(sentence).join(", ")}</li>
                {event.clashes.map((text) => (
                  <li key={text} className="text-warning">
                    {text}
                  </li>
                ))}
                {event.clashes.length === 0 ? <li>Nothing collides.</li> : null}
              </ul>
            ),
          },
        ];
      case "vision_critique": {
        const { issues, passed } = event.critique;
        return [
          {
            key,
            title: "Checked it for printing",
            note: issues.length ? plural(issues.length, "warning") : "No problems",
            body: (
              <ul className="flex flex-col gap-1">
                {issues.map((issue) => (
                  <li key={issue.code} className="text-warning">
                    {issue.message}
                  </li>
                ))}
                {passed.map((text) => (
                  <li key={text}>{text}</li>
                ))}
              </ul>
            ),
          },
        ];
      }
      case "agent_text":
        return event.thought
          ? [
              {
                key,
                title: "Thought about it",
                note: "",
                body: (
                  <p className="max-h-64 overflow-auto break-words whitespace-pre-wrap">
                    {event.text.trim()}
                  </p>
                ),
              },
            ]
          : [];
      case "agent_activity": {
        if (event.activity !== "reviewing") return [];
        const answer = events.slice(i + 1).find((e) => e.type === "agent_text" && !e.thought);
        if (answer?.type !== "agent_text") return [];
        return [
          {
            key,
            title: `${event.agent} checked the result`,
            note: answer.text.includes("```") ? "Changes needed" : "",
            body: answer.text.split("```")[0].trim() || "It sent a corrected part.",
          },
        ];
      }
      case "tool_refused":
        return [
          {
            key,
            title: "Blocked a tool",
            note: event.tool,
            body: "Nozzle only lets agents write the part, not run commands or read files.",
          },
        ];
      case "agent_message":
      case "attempt_started":
      case "artifact_ready":
      case "needs_input":
      case "job_finished":
      case "part_grew":
        return [];
      default: {
        const unhandled: never = event;
        return unhandled;
      }
    }
  });
  const files = events.filter((e): e is Artifact => e.type === "artifact_ready");
  if (files.length > 0) {
    steps.push({
      key: "files",
      title: `Saved ${plural(files.length, "file")}`,
      note: "",
      body: <Files files={files} />,
    });
  }
  return steps;
}

function Files({ files }: { files: Artifact[] }) {
  return (
    <div className="flex flex-col gap-1.5">
      <Table rows={files.map((f) => [FILE_NAMES[f.kind] ?? f.kind, bytes(f.bytes)])} />
      {isDesktop ? (
        <Button
          variant="outline"
          size="xs"
          className="self-start"
          onClick={() => void revealPath(files[0].path)}
        >
          <FolderOpen data-icon="inline-start" />
          {REVEAL_LABEL}
        </Button>
      ) : null}
    </div>
  );
}

function Table({ rows }: { rows: Array<[string, string]> }) {
  return (
    <dl className="grid grid-cols-[1fr_auto] gap-x-4 gap-y-0.5">
      {rows.map(([label, value]) => (
        <div key={label} className="contents">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="text-right tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
