import { ChevronRight, CircleAlert, TriangleAlert } from "lucide-react";
import { useEffect, useRef } from "react";
import { SentAttachments } from "@/components/Attachments";
import { Progress } from "@/components/Progress";
import { Steps } from "@/components/Steps";
import { Button } from "@/components/ui/button";
import { plural, sentence } from "@/lib/format";
import type { Turn, Version } from "@/lib/types";
import { cn } from "@/lib/utils";

type Props = {
  turns: Turn[];
  versions: Version[];
  selected: number | null;
  busy: boolean;
  /** Set when an agent could answer what the built-in rules did not understand. */
  suggestAgent: boolean;
  onSelect: (attempt: number) => void;
  onSend: (text: string) => void;
  /** Sends a failed message again, with its attachments. */
  onRetry: (turn: Turn) => void;
};

export function Thread(props: Props) {
  const { turns, versions, selected, busy, suggestAgent, onSelect, onSend, onRetry } = props;
  const end = useRef<HTMLDivElement>(null);
  const last = turns[turns.length - 1];
  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [turns.length, last?.status]);

  return (
    <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" role="log" aria-live="polite">
      <div className="flex flex-col gap-6 px-4 pt-2 pb-6">
        {turns.map((turn) => (
          <article key={turn.id} className="flex flex-col gap-3">
            <SentAttachments pictures={turn.pictures} models={turn.models} />
            {turn.origin === "message" ? (
              <p className="max-w-[88%] self-end rounded-2xl rounded-br-sm bg-secondary px-3.5 py-2 text-sm leading-relaxed break-words whitespace-pre-wrap">
                {turn.text}
              </p>
            ) : turn.versions.length === 0 ? (
              <p className="text-[13px] text-muted-foreground">{turn.text}</p>
            ) : null}
            <Reply
              turn={turn}
              versions={versions.filter((v) => turn.versions.includes(v.attempt))}
              selected={selected}
              busy={busy}
              suggestAgent={suggestAgent}
              onSelect={onSelect}
              onSend={onSend}
              onRetry={onRetry}
            />
          </article>
        ))}
        <div ref={end} />
      </div>
    </div>
  );
}

function Reply({
  turn,
  versions,
  selected,
  busy,
  suggestAgent,
  onSelect,
  onSend,
  onRetry,
}: Omit<Props, "turns"> & { turn: Turn }) {
  const question = turn.events.find((e) => e.type === "needs_input");
  const last = versions[versions.length - 1];

  return (
    <div className="flex flex-col gap-3 text-sm leading-relaxed">
      {versions.map((version, i) => (
        <div key={version.attempt} className="flex flex-col gap-2">
          <p>{explain(version, versions[i - 1])}</p>
          <VersionCard
            version={version}
            active={version.attempt === selected}
            onSelect={() => onSelect(version.attempt)}
          />
        </div>
      ))}

      {last ? <Notes version={last} /> : null}
      {turn.status === "running" ? <Progress events={turn.events} /> : null}
      {turn.status === "stopped" ? <p className="text-muted-foreground">Stopped.</p> : null}

      {question ? (
        <>
          <p className="whitespace-pre-wrap">{question.message}</p>
          {suggestAgent ? (
            <p className="text-muted-foreground">
              An agent can design parts like this. Choose one in the box below.
            </p>
          ) : null}
          {question.suggestions.length > 0 ? (
            <div className="flex flex-col items-start gap-1.5">
              {question.suggestions.map((text) => (
                <Button
                  key={text}
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  className="h-auto min-h-7 max-w-full py-1 text-left whitespace-normal"
                  onClick={() => onSend(text)}
                >
                  {text}
                </Button>
              ))}
            </div>
          ) : null}
        </>
      ) : null}

      {turn.status === "failed" ? (
        <div className="flex flex-col items-start gap-2">
          <p className="flex gap-2 break-words text-destructive">
            <CircleAlert className="mt-1 size-3.5 shrink-0" />
            <span className="min-w-0">{turn.error}</span>
          </p>
          {turn.origin === "message" ? (
            <Button variant="outline" size="sm" disabled={busy} onClick={() => onRetry(turn)}>
              Try again
            </Button>
          ) : null}
        </div>
      ) : null}

      {turn.status !== "question" ? <Steps events={turn.events} /> : null}
    </div>
  );
}

function explain(version: Version, before: Version | undefined): string {
  if (!version.spec) return version.changes.map((c) => `${c}.`).join(" ") || version.summary;
  if (before) {
    const problem = before.critique.issues.find((i) => i.fix)?.message ?? "";
    return `${problem} I fixed that in v${version.attempt}. ${version.changes.map((c) => `${c}.`).join(" ")}`.trim();
  }
  if (version.changes.length > 0) return `${version.changes.join(". ")}.`;
  return `${sentence(version.summary)}.`;
}

function Notes({ version }: { version: Version }) {
  if (!version.spec) return null;
  const { assumptions, ignored } = version.spec;
  if (assumptions.length === 0 && ignored.length === 0) return null;
  return (
    <div className="flex flex-col gap-1 text-[13px] text-muted-foreground">
      {assumptions.length > 0 ? <p>You didn't say, so I used: {assumptions.join(", ")}.</p> : null}
      {ignored.length > 0 ? (
        <p>I didn't understand: {ignored.map((word) => `“${word}”`).join(", ")}.</p>
      ) : null}
    </div>
  );
}

function VersionCard({
  version,
  active,
  onSelect,
}: {
  version: Version;
  active: boolean;
  onSelect: () => void;
}) {
  const warnings = version.critique.issues.length;
  const collisions = version.assembly?.clashes.length ?? 0;
  const problems = [
    ...(collisions ? [plural(collisions, "collision")] : []),
    ...(warnings ? [plural(warnings, "print warning")] : []),
  ];
  return (
    <button
      type="button"
      onClick={onSelect}
      aria-pressed={active}
      className={cn(
        "group flex w-full items-center gap-3 rounded-2xl border p-2 pr-3 text-left transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
        active ? "border-primary bg-muted" : "border-border hover:bg-muted",
      )}
    >
      <img
        src={`data:image/png;base64,${version.thumbnail}`}
        alt=""
        className="size-16 shrink-0 rounded-[10px] bg-plate object-contain p-1"
      />
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">Version {version.attempt}</span>
        <span
          className={cn(
            "flex items-center gap-1 text-[13px]",
            problems.length ? "text-warning" : "text-muted-foreground",
          )}
        >
          {problems.length ? <TriangleAlert className="size-3" /> : null}
          {problems.join(", ") || "Ready to print"}
        </span>
      </span>
      <ChevronRight className="size-4 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100" />
    </button>
  );
}
