import type { Matrix4 } from "three";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createClock } from "@/lib/clock";
import type { Assembly, Axis, MeshBuffers, Version, View } from "@/lib/types";
import { isCycle, meshBounds } from "@/scene/layout";

const MAX_COMPARED = 3;
const MOTION_SECONDS = 2.5;
const CUT_SECONDS = 6;

/** Tells the view cube how the camera is turned, on every frame it moves. */
function createTurn() {
  let listener: ((matrix: Matrix4) => void) | null = null;
  let last: Matrix4 | null = null;
  return {
    tell: (matrix: Matrix4) => {
      last = matrix;
      listener?.(matrix);
    },
    follow: (next: (matrix: Matrix4) => void) => {
      listener = next;
      if (last) next(last);
      return () => {
        listener = null;
      };
    },
  };
}

export type Turning = ReturnType<typeof createTurn>;

type Draft = { mesh: MeshBuffers; assembled: boolean } | null;

/** What is shown on the plate, and how it is looked at. */
export function useStage(
  sessionId: string,
  versions: Version[],
  current: Version | null,
  draft: Draft,
) {
  const [camera, setCamera] = useState<{ view: View | null; key: number }>({ view: "iso", key: 0 });
  const [overhang, setOverhang] = useState(true);
  const [measuring, setMeasuring] = useState(false);
  const [pointing, setPointing] = useState(false);
  const [markKind, setMarkKind] = useState<"surface" | "part" | "area">("surface");
  const [axis, setAxis] = useState<Axis | null>(null);
  const [together, setTogether] = useState(true);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [compared, setCompared] = useState<number[] | null>(null);
  const [turning] = useState(createTurn);
  const [cut] = useState(() => createClock(0.5, CUT_SECONDS));

  const assembly: Assembly | null = draft ? null : (current?.assembly ?? null);
  const assembled = assembly !== null && together && !compared;
  const motion = useMemo(
    () => createClock(0, MOTION_SECONDS, assembly && isCycle(assembly) ? "again" : "back"),
    [assembly],
  );
  const apart = useMemo(() => createClock(0), [assembly]);

  const shown = useMemo(() => {
    if (compared) return versions.filter((v) => compared.includes(v.attempt));
    return current ? [current] : [];
  }, [compared, current, versions]);

  /** Frames everything again, from the same side unless the camera was turned by hand. */
  const refit = useCallback(() => setCamera((c) => ({ ...c, key: c.key + 1 })), []);
  const fit = useCallback(() => setCamera((c) => ({ view: c.view ?? "iso", key: c.key + 1 })), []);
  const setView = useCallback((view: View) => setCamera((c) => ({ view, key: c.key + 1 })), []);
  const freeOrbit = useCallback(() => setCamera((c) => ({ ...c, view: null })), []);

  const latest = versions[versions.length - 1]?.attempt;
  useEffect(() => {
    setCompared(null);
    fit();
  }, [fit, latest, sessionId]);
  const framed = useRef({ span: 0, fits: 0 });
  const span = draft ? Math.max(...Object.values(meshBounds(draft.mesh).size), 1) : 0;
  useEffect(() => {
    if (!draft) {
      framed.current = { span: 0, fits: 0 };
      return;
    }
    // Once the user has turned the view, leave the camera where they put it.
    if (camera.view === null) return;
    const grew = framed.current.span === 0 || span > framed.current.span * 1.15;
    if (!grew || framed.current.fits >= 4) return;
    framed.current = { span, fits: framed.current.fits + 1 };
    refit();
  }, [camera.view, draft, refit, span]);
  useEffect(() => {
    setHidden(new Set());
    setAxis(null);
    setMeasuring(false);
    setPointing(false);
  }, [sessionId]);

  const compare = useCallback(
    (on: boolean) => {
      if (!on) {
        setCompared(null);
      } else {
        const at = versions.findIndex((v) => v.attempt === current?.attempt);
        const pair = at > 0 ? versions.slice(at - 1, at + 1) : versions.slice(0, 2);
        setCompared(pair.map((v) => v.attempt));
      }
      fit();
    },
    [current, fit, versions],
  );

  const toggleCompared = useCallback((attempt: number) => {
    setCompared((list) => {
      if (!list) return list;
      if (!list.includes(attempt)) return [...list, attempt].slice(-MAX_COMPARED);
      return list.length > 1 ? list.filter((a) => a !== attempt) : list;
    });
  }, []);

  const toggleHidden = useCallback((name: string) => {
    setHidden((names) => {
      const next = new Set(names);
      if (!next.delete(name)) next.add(name);
      return next;
    });
  }, []);

  const setAssembled = useCallback(
    (on: boolean) => {
      setTogether(on);
      setCompared(null);
      fit();
    },
    [fit],
  );

  /** Jumps to a moment of the motion, to show what happens there. */
  const showMoment = useCallback(
    (time: number) => {
      setTogether(true);
      setCompared(null);
      apart.set(0);
      motion.set(time);
    },
    [apart, motion],
  );

  return {
    camera,
    turning,
    shown,
    draft,
    glide: draft !== null,
    assembly,
    assembled,
    motion,
    apart,
    hidden,
    compared,
    overhang,
    measuring,
    pointing,
    markKind,
    setPointing,
    setMarkKind,
    axis,
    cut,
    setView,
    fit,
    refit,
    freeOrbit,
    setOverhang,
    setMeasuring,
    setAxis,
    setAssembled,
    showMoment,
    toggleHidden,
    compare,
    stopComparing: useCallback(() => setCompared(null), []),
    toggleCompared,
  };
}

export type StageState = ReturnType<typeof useStage>;
