import { type ReactNode, useMemo, useRef } from "react";
import { AssemblyBar, SectionBar } from "@/components/StageBars";
import { ToolBar } from "@/components/ToolBar";
import { VersionStrip } from "@/components/VersionStrip";
import { ViewCube } from "@/components/ViewCube";
import { useInsets } from "@/hooks/useInsets";
import type { StageState } from "@/hooks/useStage";
import type { Bed, Mark, Version } from "@/lib/types";
import { cn } from "@/lib/utils";
import { BuildPlate } from "@/scene/BuildPlate";
import { PlateErrorBoundary } from "@/scene/PlateErrorBoundary";

type Props = {
  stage: StageState;
  bed: Bed;
  versions: Version[];
  selected: number | null;
  onSelect: (attempt: number) => void;
  onMark: (mark: Mark) => void;
  /** Panels that float over the plate, which is framed in what they leave clear. */
  left: ReactNode;
  right: ReactNode;
  /** Sits in the corner of an empty plate. */
  header: ReactNode;
  bedMenu: ReactNode;
  /** Fills the lower part of the window before the first part exists. */
  children: ReactNode;
};

/** The whole window: the plate, with everything else floating over it. */
export function Stage(props: Props) {
  const { stage, bed, versions, selected, onSelect, left, right, header, bedMenu, children } = props;
  const { shown, draft, assembly, assembled, hidden, axis, cut, measuring, camera } = stage;
  const hiddenParts = useMemo(
    () => new Set(assembly?.parts.flatMap((part, i) => (hidden.has(part.name) ? [i] : []))),
    [assembly, hidden],
  );
  const section = useMemo(() => (axis ? { axis, at: cut } : null), [axis, cut]);

  const room = useRef<HTMLDivElement>(null);
  const clear = useRef<HTMLDivElement>(null);
  const insets = useInsets(room, clear);

  return (
    <div ref={room} className="relative h-svh overflow-hidden bg-room">
      <div className={cn("absolute inset-0", measuring && "cursor-crosshair")}>
        <PlateErrorBoundary>
          <BuildPlate
            bed={bed}
            versions={shown}
            draft={draft}
            assembled={assembled}
            glide={stage.glide}
            hidden={hiddenParts}
            motion={stage.motion}
            apart={stage.apart}
            section={section}
            measuring={measuring}
            pointing={stage.pointing}
            markKind={stage.markKind}
            onMark={props.onMark}
            overhang={stage.overhang}
            view={camera.view}
            viewKey={camera.key}
            insets={insets}
            onFreeOrbit={stage.freeOrbit}
            onTurn={stage.turning.tell}
          />
        </PlateErrorBoundary>
      </div>

      <div className="pointer-events-none absolute inset-0 flex gap-3 p-3 *:pointer-events-auto">
        {left}
        <div className="@container/stage pointer-events-none! relative flex min-w-0 flex-1 flex-col *:pointer-events-auto">
          <div
            ref={clear}
            className={cn(
              "pointer-events-none!",
              children ? "mt-4 min-h-0 flex-1" : "absolute inset-x-0 top-12 bottom-32",
            )}
          />
          <div className="pointer-events-none! absolute inset-x-0 top-0 flex items-start justify-between gap-3 *:pointer-events-auto">
            {header}
            {shown.length > 0 || draft ? <ToolBar stage={stage} /> : null}
            <div className="ml-auto flex items-start gap-1">
              {bedMenu}
              <ViewCube turning={stage.turning} onView={stage.setView} onFit={stage.fit} />
            </div>
          </div>

          {children ? (
            <div className="mx-auto w-full max-w-2xl shrink-0 pb-3">{children}</div>
          ) : (
            <div className="pointer-events-none! mt-auto flex flex-col items-center gap-2 *:pointer-events-auto">
              {stage.pointing ? (
                <div className="flex gap-1 rounded-xl bg-card p-1 shadow-panel">
                  {(["surface", "part", "area"] as const).map((kind) => (
                    <button
                      key={kind}
                      type="button"
                      aria-pressed={stage.markKind === kind}
                      className="rounded-lg px-2.5 py-1 text-[13px] capitalize aria-pressed:bg-muted"
                      onClick={() => stage.setMarkKind(kind)}
                    >
                      {kind}
                    </button>
                  ))}
                </div>
              ) : null}
              {measuring ? (
                <p className="pointer-events-none! rounded-lg bg-card px-3 py-1.5 text-[13px] shadow-panel">
                  Click two points on the part. Corners snap.
                </p>
              ) : null}
              {axis && shown.length > 0 ? <SectionBar stage={stage} versions={shown} /> : null}
              {assembled ? <AssemblyBar stage={stage} /> : null}
              {versions.length > 1 ? (
                <VersionStrip
                  versions={versions}
                  selected={selected}
                  compared={stage.compared}
                  onSelect={onSelect}
                  onCompare={stage.compare}
                  onToggle={stage.toggleCompared}
                />
              ) : null}
            </div>
          )}
        </div>
        {right}
      </div>
    </div>
  );
}
