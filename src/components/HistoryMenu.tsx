import { ChevronDown, Trash2 } from "lucide-react";
import { useState } from "react";
import { Logo } from "@/components/Logo";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { sentence } from "@/lib/format";
import type { Session } from "@/lib/types";
import { cn } from "@/lib/utils";

type Props = {
  current: Session;
  history: Session[];
  busy: boolean;
  error: string | null;
  onOpen: (session: Session) => void;
  onDelete: (id: string) => void;
};

export function HistoryMenu({ current, history, busy, error, onOpen, onDelete }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger render={<Button variant="ghost" size="sm" className="h-9 max-w-80 min-w-0 shrink px-1.5 text-sm" />}>
        <Logo className="size-6!" />
        <span className="truncate">{sentence(current.title) || "Nozzle"}</span>
        <ChevronDown data-icon="inline-end" className="text-muted-foreground" />
      </PopoverTrigger>
      <PopoverContent align="start" className="w-80 p-1.5">
        {error ? <p className="px-2 py-1.5 text-[13px] text-destructive">{error}</p> : null}
        {!error && history.length === 0 ? (
          <p className="px-2 py-1.5 text-[13px] text-muted-foreground">
            Parts you build are kept here.
          </p>
        ) : null}
        <ul className="max-h-96 overflow-y-auto">
          {history.map((session) => {
            const last = session.versions[session.versions.length - 1];
            return (
              <li
                key={session.id}
                className={cn(
                  "group flex items-center rounded-lg pr-1 focus-within:bg-muted hover:bg-muted",
                  session.id === current.id && "bg-muted",
                )}
              >
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    onOpen(session);
                    setOpen(false);
                  }}
                  className="flex min-w-0 flex-1 items-center gap-2.5 p-1.5 text-left outline-none"
                >
                  <span className="size-10 shrink-0 rounded-md bg-plate p-0.5">
                    {last ? (
                      <img src={`data:image/png;base64,${last.thumbnail}`} alt="" className="size-full" />
                    ) : null}
                  </span>
                  <span className="min-w-0">
                    <span className="block truncate text-[13px]">{sentence(session.title)}</span>
                    <span className="block text-xs text-muted-foreground">
                      {when(session.updatedAt)}
                    </span>
                  </span>
                </button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  disabled={busy}
                  aria-label={`Delete ${session.title}`}
                  className="text-muted-foreground opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                  onClick={() => onDelete(session.id)}
                >
                  <Trash2 />
                </Button>
              </li>
            );
          })}
        </ul>
      </PopoverContent>
    </Popover>
  );
}

function when(time: number): string {
  const date = new Date(time);
  const today = new Date().toDateString() === date.toDateString();
  return today
    ? date.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
