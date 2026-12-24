import { Check, ChevronDown, LoaderCircle } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import type { Agents } from "@/hooks/useAgents";
import { cn } from "@/lib/utils";

/** Chooses what writes the part: an agent with one of its models, or the fixed rules. */
export function AgentMenu({ agents: state, disabled }: { agents: Agents; disabled: boolean }) {
  const { agents, agent, choice, models, pending, errors, refresh, choose, chooseModel } = state;
  const model = choice?.model ?? models?.current ?? null;
  const modelName = models?.available
    .find((m) => m.id === model)
    ?.name.replace(/\s*\(.*\)$/, "");

  return (
    <Popover onOpenChange={(open) => open && void refresh()}>
      <PopoverTrigger
        render={
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={disabled}
            className="min-w-0 shrink font-normal text-muted-foreground"
          />
        }
      >
        <span className="truncate">
          {agent?.name ?? "Built-in rules"}
          {agent && modelName ? <span className="pl-1.5 opacity-80">{modelName}</span> : null}
        </span>
        <ChevronDown data-icon="inline-end" />
      </PopoverTrigger>
      <PopoverContent align="end" side="top" className="w-72 p-1.5">
        <Heading>Parts are written by</Heading>
        <Choice
          name="Built-in rules"
          note="Simple shapes only"
          selected={!agent}
          disabled={pending !== null}
          onClick={() => choose(null)}
        />
        {agents?.map((info) => (
          <div key={info.id}>
            <Choice
              name={info.name}
              note={
                pending === info.id
                  ? info.state === "needs_adapter"
                    ? "Setting up"
                    : "Connecting"
                  : info.state === "needs_adapter"
                    ? "Needs a small download"
                    : null
              }
              selected={agent?.id === info.id}
              busy={pending === info.id}
              disabled={pending !== null}
              onClick={() => choose(info)}
            />
            {errors[info.id] ? (
              <p className="px-2 pt-0.5 pb-1.5 text-xs leading-snug text-destructive" role="alert">
                {errors[info.id]}
              </p>
            ) : null}
          </div>
        ))}
        {agents?.length === 0 ? (
          <p className="px-2 py-1.5 text-xs leading-snug text-muted-foreground">
            Install Claude Code, Codex, Cursor's CLI or Kimi to have an agent write parts.
          </p>
        ) : null}

        {models && models.available.length > 0 ? (
          <div className="mt-1.5 border-t border-border pt-1.5">
            <Heading>Model</Heading>
            <div className="max-h-52 overflow-y-auto overscroll-contain">
              {models.available.map((m) => (
                <Choice
                  key={m.id}
                  name={m.name}
                  selected={m.id === model}
                  onClick={() => chooseModel(m.id)}
                />
              ))}
            </div>
          </div>
        ) : null}
      </PopoverContent>
    </Popover>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return <p className="px-2 pt-1 pb-1 text-xs text-muted-foreground">{children}</p>;
}

function Choice({
  name,
  note,
  selected,
  busy,
  disabled,
  onClick,
}: {
  name: string;
  note?: string | null;
  selected: boolean;
  busy?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      disabled={disabled}
      onClick={onClick}
      className={cn(
        "flex min-h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-[13px] outline-none hover:bg-muted focus-visible:bg-muted",
        disabled && !busy && "opacity-60",
      )}
    >
      <span className="min-w-0 flex-1 truncate">{name}</span>
      {note ? <span className="shrink-0 text-xs text-muted-foreground">{note}</span> : null}
      {busy ? <LoaderCircle className="size-3.5 shrink-0 animate-spin" /> : null}
      {selected && !busy ? <Check className="size-3.5 shrink-0" /> : null}
    </button>
  );
}
