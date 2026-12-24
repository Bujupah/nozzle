import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { runHarness, stopHarness } from "@/lib/backend";
import { deleteSession, listSessions, saveSession } from "@/lib/sessions";
import type {
  AgentChoice,
  Bed,
  Exchange,
  HarnessEvent,
  JobRequest,
  Mark,
  Picture,
  Session,
  StepEvent,
  Turn,
  Version,
} from "@/lib/types";

type Action =
  | { type: "reset"; session: Session }
  | { type: "turn_started"; turn: Turn }
  | { type: "event"; turnId: string; event: HarnessEvent }
  | { type: "turn_ended"; turnId: string; error: string | null }
  | { type: "selected"; attempt: number };

function blank(): Session {
  return {
    id: crypto.randomUUID(),
    title: "",
    updatedAt: Date.now(),
    turns: [],
    versions: [],
    selected: null,
  };
}

function updateTurn(session: Session, id: string, change: (turn: Turn) => Turn): Session {
  return { ...session, turns: session.turns.map((t) => (t.id === id ? change(t) : t)) };
}

/** Streamed text grows the last event instead of adding one for every few words. */
function append(events: StepEvent[], event: StepEvent): StepEvent[] {
  const last = events[events.length - 1];
  if (
    event.type === "agent_text" &&
    last?.type === "agent_text" &&
    last.thought === event.thought &&
    last.attempt === event.attempt
  ) {
    return [...events.slice(0, -1), { ...last, text: last.text + event.text }];
  }
  if (event.type === "part_grew") {
    return [...events.filter((e) => e.type !== "part_grew" || e.attempt !== event.attempt), event];
  }
  return [...events, event];
}

/** The conversation as an agent needs it: what was asked, and what came of it. */
function recall(session: Session): Exchange[] {
  return session.turns.flatMap((turn): Exchange[] => {
    const built = session.versions.filter((v) => turn.versions.includes(v.attempt)).pop();
    const question = turn.events.find((e) => e.type === "needs_input");
    const reply = built?.summary || question?.message;
    return reply ? [{ user: turn.text, reply }] : [];
  });
}

const KEPT_PICTURES = 4;

function checks(): number {
  const saved = Number(localStorage.getItem("nozzle.checks"));
  return saved >= 1 && saved <= 3 ? saved : 3;
}

function titleOf(turn: Turn): string {
  return turn.opened?.replace(/\.[^.]+$/, "") ?? turn.text;
}

function reduce(session: Session, action: Action): Session {
  switch (action.type) {
    case "reset":
      return action.session;
    case "turn_started":
      return {
        ...session,
        title: session.title || titleOf(action.turn),
        turns: [...session.turns, action.turn],
      };
    case "event": {
      const { event, turnId } = action;
      if (event.type === "version_ready") {
        const { version } = event;
        const turn = session.turns.find((t) => t.id === turnId);
        return updateTurn(
          {
            ...session,
            // A part is named after the first message that produced one.
            title: session.versions.length || !turn ? session.title : titleOf(turn),
            versions: [...session.versions, version],
            selected: version.attempt,
          },
          turnId,
          (turn) => ({ ...turn, versions: [...turn.versions, version.attempt] }),
        );
      }
      return updateTurn(session, turnId, (turn) => {
        const events = append(turn.events, event);
        if (event.type === "needs_input") return { ...turn, events, status: "question" };
        if (event.type === "job_finished" && event.stopped) {
          return { ...turn, events, status: "stopped" };
        }
        if (event.type === "job_finished" && !event.ok && turn.status === "running") {
          return { ...turn, events, status: "failed", error: event.message };
        }
        return { ...turn, events };
      });
    }
    case "turn_ended":
      return updateTurn({ ...session, updatedAt: Date.now() }, action.turnId, (turn) => {
        if (action.error) return { ...turn, status: "failed", error: action.error };
        return turn.status === "running" ? { ...turn, status: "done" } : turn;
      });
    case "selected":
      return { ...session, selected: action.attempt };
    default: {
      const unhandled: never = action;
      return unhandled;
    }
  }
}

type RunOptions = {
  text: string;
  origin: Turn["origin"];
  params?: Record<string, number>;
  colors?: Record<string, string>;
  pictures?: Picture[];
  models?: string[];
  marks?: Mark[];
  /** A model file to put on the plate as it is. */
  opened?: string;
  fix?: boolean;
};

export function useSession(bed: Bed, agent: AgentChoice | null) {
  const [session, dispatch] = useReducer(reduce, undefined, blank);
  const [history, setHistory] = useState<Session[]>([]);
  const [storageError, setStorageError] = useState<string | null>(null);
  const running = useRef(false);
  const busy = session.turns.some((t) => t.status === "running");
  const current: Version | null =
    session.versions.find((v) => v.attempt === session.selected) ?? null;
  const growing = session.turns.find((t) => t.status === "running");
  const grown = growing?.events.findLast((e) => e.type === "part_grew");
  const draft =
    grown?.type === "part_grew" && !session.versions.some((v) => v.attempt === grown.attempt)
      ? grown
      : null;

  const refresh = useCallback(async () => {
    try {
      setHistory(await listSessions());
      setStorageError(null);
    } catch (err) {
      setStorageError(`Past parts are unavailable: ${String(err)}`);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (busy || session.turns.length === 0) return;
    saveSession(session)
      .then(refresh)
      .catch((err) => setStorageError(`This part could not be saved: ${String(err)}`));
  }, [busy, session, refresh]);

  const run = useCallback(
    async ({
      text,
      origin,
      params = {},
      colors = {},
      pictures = [],
      models = [],
      marks = [],
      opened,
      fix = false,
    }: RunOptions) => {
      if (running.current) return;
      running.current = true;
      // A file that is opened starts a part of its own.
      const from = opened && session.versions.length > 0 ? blank() : session;
      if (from !== session) dispatch({ type: "reset", session: from });
      const base = from === session ? current : null;
      const turn: Turn = {
        id: crypto.randomUUID(),
        text,
        origin,
        status: "running",
        events: [],
        versions: [],
        error: null,
        pictures,
        models,
        marks,
        opened: opened ?? null,
      };
      dispatch({ type: "turn_started", turn });
      const request: JobRequest = {
        prompt: origin === "message" ? text : "",
        bed,
        agent: origin === "message" ? agent : null,
        base: base?.spec ?? null,
        base_source: base?.source ?? null,
        history: recall(from),
        params,
        colors,
        // Agents start afresh with every message, so earlier attachments go along.
        pictures: [...from.turns.flatMap((t) => t.pictures), ...pictures].slice(-KEPT_PICTURES),
        models: [...new Set([...from.turns.flatMap((t) => t.models), ...models])],
        marks,
        open: opened ?? null,
        fix,
        first_attempt: Math.max(0, ...from.versions.map((v) => v.attempt)) + 1,
        max_attempts: origin === "message" ? checks() : 1,
      };
      let error: string | null = null;
      try {
        await runHarness(request, (event) => dispatch({ type: "event", turnId: turn.id, event }));
      } catch (err) {
        error = err instanceof Error ? err.message : String(err);
      }
      dispatch({ type: "turn_ended", turnId: turn.id, error });
      running.current = false;
    },
    [agent, bed, current, session],
  );

  const stop = useCallback(() => {
    // A job that can no longer be stopped is about to end by itself.
    stopHarness().catch(() => undefined);
  }, []);

  const select = useCallback((attempt: number) => dispatch({ type: "selected", attempt }), []);

  const startNew = useCallback(() => {
    if (!running.current) dispatch({ type: "reset", session: blank() });
  }, []);

  const openSession = useCallback((saved: Session) => {
    if (!running.current) dispatch({ type: "reset", session: saved });
  }, []);

  const removeSession = useCallback(
    async (id: string) => {
      if (id === session.id) startNew();
      try {
        await deleteSession(id);
      } catch (err) {
        setStorageError(`That part could not be deleted: ${String(err)}`);
        return;
      }
      await refresh();
    },
    [refresh, session.id, startNew],
  );

  return {
    session,
    current,
    draft,
    busy,
    history,
    storageError,
    run,
    stop,
    select,
    startNew,
    openSession,
    removeSession,
  };
}
