import { useEffect } from "react";
import type { StageState } from "@/hooks/useStage";
import { VIEWS } from "@/lib/types";

type Actions = {
  onExport: () => void;
  onNew: () => void;
  onOpen: () => void;
  onPrompt: () => void;
  /** Goes to the next or previous version. */
  onStep: (by: number) => void;
};

export function useShortcuts(stage: StageState, actions: Actions) {
  useEffect(() => {
    const commands: Record<string, () => void> = {
      e: actions.onExport,
      n: actions.onNew,
      o: actions.onOpen,
    };
    const hasPart = stage.shown.length > 0;
    const keys: Record<string, () => void> = {
      f: stage.fit,
      o: () => stage.setOverhang(!stage.overhang),
      x: () => hasPart && stage.setAxis(stage.axis ? null : "y"),
      m: () => hasPart && stage.setMeasuring(!stage.measuring),
      s: () => hasPart && stage.setPointing(!stage.pointing),
      a: () => stage.assembly && stage.setAssembled(!stage.assembled),
      " ": () => stage.assembled && stage.motion.toggle(),
      "[": () => actions.onStep(-1),
      "]": () => actions.onStep(1),
      "/": actions.onPrompt,
      Escape: () => (stage.measuring ? stage.setMeasuring(false) : stage.setAxis(null)),
    };
    VIEWS.forEach((view, i) => {
      keys[i + 1] = () => stage.setView(view);
    });

    function onKey(e: KeyboardEvent) {
      if (e.defaultPrevented || e.altKey) return;
      if (e.metaKey || e.ctrlKey) {
        const command = e.shiftKey ? undefined : commands[e.key.toLowerCase()];
        if (!command) return;
        e.preventDefault();
        command();
        return;
      }
      const target = e.target instanceof HTMLElement ? e.target : null;
      if (target?.closest("input:not([type=range]), textarea, [role=menu], [role=dialog]")) return;
      // A focused button already answers to the space bar.
      if (e.key === " " && target?.closest("button")) return;
      const action = keys[e.key];
      if (!action) return;
      e.preventDefault();
      action();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [actions, stage]);
}
