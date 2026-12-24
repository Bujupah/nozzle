import { useEffect, useState } from "react";
import { Printing } from "@/components/Printing";
import { plural } from "@/lib/format";
import type { Activity, StepEvent } from "@/lib/types";

const SHOWN_THOUGHT = 220;

const LABELS: Record<Activity, (agent: string) => string> = {
  connecting: (agent) => `Connecting to ${agent}`,
  writing: (agent) => `${agent} is designing the part`,
  correcting: (agent) => `${agent} is correcting its source`,
  reviewing: (agent) => `${agent} is checking the result`,
};

/** What is happening right now, with the end of the agent's own words. */
export function Progress({ events }: { events: StepEvent[] }) {
  const at = events.findLastIndex((e) => e.type === "agent_activity");
  const activity = events[at];
  const label =
    activity?.type === "agent_activity" ? LABELS[activity.activity](activity.agent) : "Building";
  const last = at >= 0 ? events[events.length - 1] : undefined;
  const grown = events.findLast((e) => e.type === "part_grew");

  return (
    <div className="flex flex-col gap-2">
      <p className="flex items-center gap-3 font-medium">
        <Printing className="h-9 shrink-0" />
        {label}
        <Seconds key={at} />
      </p>
      {grown?.type === "part_grew" && grown.added.length > 0 ? (
        <p className="text-[13px] text-muted-foreground">Added: {grown.added.join(", ")}</p>
      ) : null}
      {last?.type === "agent_text" ? (
        <p className="line-clamp-3 text-[13px] break-words text-muted-foreground">
          {last.thought ? tail(last.text) : soFar(last.text)}
        </p>
      ) : null}
    </div>
  );
}

function Seconds() {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const started = Date.now();
    const timer = setInterval(() => setSeconds(Math.floor((Date.now() - started) / 1000)), 1000);
    return () => clearInterval(timer);
  }, []);
  // Hidden from the live region, which would otherwise announce every second.
  return seconds > 2 ? (
    <span aria-hidden className="text-[13px] font-normal text-muted-foreground tabular-nums">
      {seconds} s
    </span>
  ) : null;
}

function tail(text: string): string {
  const flat = text.replace(/[*#`]+/g, "").replace(/\s+/g, " ").trim();
  return flat.length > SHOWN_THOUGHT ? `…${flat.slice(-SHOWN_THOUGHT)}` : flat;
}

function soFar(text: string): string {
  const [said, code] = text.split("```", 2);
  return code ? `${said.trim()} (${plural(code.split("\n").length - 1, "line")} written)` : said.trim();
}
