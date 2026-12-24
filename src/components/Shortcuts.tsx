import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";

const ROWS: Array<[string, string]> = [
  ["New chat", "⌘N"],
  ["Open a model", "⌘O"],
  ["Settings", "⌘,"],
  ["Export 3MF", "⌘E"],
  ["Export STL", "⌘⇧E"],
  ["Focus the prompt", "⌘L"],
  ["Stop", "⌘."],
  ["Views", "⌘1–7"],
  ["Fit", "⌘0"],
  ["Previous or next version", "⌘[  ⌘]"],
  ["Keyboard shortcuts", "⌘/"],
  ["Overhangs, section, measure", "O  X  M"],
  ["Point at a place", "S"],
  ["Assembled view", "A"],
];

export function Shortcuts({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const apple = navigator.platform.toLowerCase().includes("mac");
  const show = (keys: string) => (apple ? keys : keys.replaceAll("⌘", "Ctrl+").replaceAll("⇧", "Shift+"));
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop className="fixed inset-0 bg-black/20" />
      <DialogContent className="fixed top-1/2 left-1/2 z-50 w-[min(26rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 rounded-2xl bg-card p-5 shadow-panel outline-none">
        <DialogTitle className="text-lg font-semibold">Keyboard shortcuts</DialogTitle>
        <DialogDescription className="sr-only">Shortcuts for Nozzle</DialogDescription>
        <dl className="mt-3 grid grid-cols-[1fr_auto] gap-x-4 gap-y-1.5 text-[13px]">
          {ROWS.map(([label, keys]) => (
            <div key={label} className="contents">
              <dt>{label}</dt>
              <dd className="text-muted-foreground tabular-nums">{show(keys)}</dd>
            </div>
          ))}
        </dl>
        <DialogClose className="mt-4 text-sm text-muted-foreground hover:text-foreground">Done</DialogClose>
      </DialogContent>
    </Dialog>
  );
}
