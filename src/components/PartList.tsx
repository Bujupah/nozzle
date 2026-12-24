import { Eye, EyeOff, TriangleAlert, Wrench } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { StageState } from "@/hooks/useStage";
import { sentence, volume } from "@/lib/format";
import type { Assembly, Clash } from "@/lib/types";
import { cn } from "@/lib/utils";

type Props = {
  assembly: Assembly;
  stage: StageState;
  busy: boolean;
  agentName: string | null;
  onAsk: (text: string) => void;
};

/** The parts of an assembly, and where they get in each other's way. */
export function PartList({ assembly, stage, busy, agentName, onAsk }: Props) {
  const { hidden, assembled, toggleHidden, showMoment } = stage;
  const moves = assembly.frames > 1;
  const name = (i: number) => assembly.parts[i].name;
  return (
    <>
      <ul className="flex flex-col">
        {assembly.parts.map((part) => {
          const off = assembled && hidden.has(part.name);
          const color = part.mesh.colors.find((run) => run.color)?.color;
          return (
            <li key={part.name} className="flex h-8 items-center gap-2 text-[13px]">
              <span
                className="size-4 shrink-0 rounded-full bg-plain ring-1 ring-foreground/15 ring-inset"
                style={color ? { background: color } : undefined}
              />
              <span className={cn("min-w-0 flex-1 truncate", off && "text-muted-foreground")}>
                {sentence(part.name)}
              </span>
              {assembled ? (
                <Button
                  variant="ghost"
                  size="icon-xs"
                  className="text-muted-foreground"
                  aria-pressed={!off}
                  aria-label={`${off ? "Show" : "Hide"} ${part.name}`}
                  title={off ? "Show" : "Hide"}
                  onClick={() => toggleHidden(part.name)}
                >
                  {off ? <EyeOff /> : <Eye />}
                </Button>
              ) : null}
            </li>
          );
        })}
      </ul>
      {assembly.clashes.map((clash) => {
        const text = describe(clash, name, assembly.frames);
        return (
          <div
            key={clash.parts.join()}
            className="mt-2 flex flex-col items-start gap-2 rounded-xl bg-warning-soft p-3 text-[13px] leading-snug"
          >
            <p>
              <TriangleAlert className="mr-1.5 inline size-3.5 -translate-y-px text-warning" />
              {text}
            </p>
            <div className="flex flex-wrap gap-1.5">
              <Button variant="outline" size="sm" onClick={() => showMoment(clash.worst / Math.max(assembly.frames - 1, 1))}>
                Show it
              </Button>
              {agentName ? (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onClick={() => onAsk(`Fix this collision: ${text}`)}
                >
                  <Wrench data-icon="inline-start" />
                  Ask {agentName} to fix it
                </Button>
              ) : null}
            </div>
          </div>
        );
      })}
      {assembly.clashes.length === 0 && assembly.parts.length > 1 ? (
        <p className="mt-1 text-[13px] text-muted-foreground">
          {moves ? "Nothing collides during the motion." : "The parts fit without colliding."}
        </p>
      ) : null}
    </>
  );
}

function describe(
  clash: Clash,
  name: (i: number) => string,
  frames: number,
): string {
  const [a, b] = clash.parts.map((i) => sentence(name(i)));
  const what = `${a} and ${b} overlap by ${volume(Math.max(clash.volume_mm3, 1))}`;
  if (frames === 1) return `${what}.`;
  if (clash.frames.length === frames) return `${what} during the whole motion.`;
  return `${what} at ${Math.round((clash.worst / (frames - 1)) * 100)}% of the motion.`;
}
