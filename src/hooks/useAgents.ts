import { useCallback, useEffect, useState } from "react";
import { agentModels, listAgents, setUpAgent } from "@/lib/backend";
import type { AgentChoice, AgentInfo, AgentModels } from "@/lib/types";

const CHOICE_KEY = "nozzle.agent";
const MODELS_KEY = "nozzle.agent-models";

function load<T>(key: string, fallback: T): T {
  try {
    return (JSON.parse(localStorage.getItem(key) ?? "null") as T | null) ?? fallback;
  } catch {
    // A damaged entry falls back to the default.
    return fallback;
  }
}

const describe = (err: unknown) => (err instanceof Error ? err.message : String(err));

/** The coding agents on this computer, and the one that writes the parts. */
export function useAgents() {
  const [agents, setAgents] = useState<AgentInfo[] | null>(null);
  const [saved, setSaved] = useState(() => load<AgentChoice | null>(CHOICE_KEY, null));
  // Asking an agent for its models starts it, so the last answer is shown meanwhile.
  const [models, setModels] = useState(() => load<Record<string, AgentModels>>(MODELS_KEY, {}));
  const [pending, setPending] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});

  const agent = agents?.find((a) => a.id === saved?.id && a.state === "ready") ?? null;
  const choice = agent ? saved : null;

  const refresh = useCallback(async () => {
    try {
      setAgents(await listAgents());
    } catch {
      setAgents([]);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);
  useEffect(() => localStorage.setItem(CHOICE_KEY, JSON.stringify(saved)), [saved]);
  useEffect(() => localStorage.setItem(MODELS_KEY, JSON.stringify(models)), [models]);

  const attempt = useCallback(async (id: string, work: () => Promise<void>) => {
    setPending(id);
    setErrors(({ [id]: _, ...rest }) => rest);
    try {
      await work();
    } catch (err) {
      setErrors((all) => ({ ...all, [id]: describe(err) }));
    } finally {
      setPending(null);
    }
  }, []);

  /** Switches to an agent once it has answered, so a signed-out one is never chosen. */
  const choose = useCallback(
    (info: AgentInfo | null) => {
      if (!info) {
        setSaved(null);
        return;
      }
      void attempt(info.id, async () => {
        if (info.state === "needs_adapter") {
          await setUpAgent(info.id);
          await refresh();
        }
        const found = await agentModels(info.id);
        setModels((all) => ({ ...all, [info.id]: found }));
        setSaved((now) => (now?.id === info.id ? now : { id: info.id, model: null }));
      });
    },
    [attempt, refresh],
  );

  const chooseModel = useCallback(
    (model: string) => setSaved((now) => (now ? { ...now, model } : now)),
    [],
  );

  return {
    agents,
    agent,
    choice,
    models: agent ? (models[agent.id] ?? null) : null,
    pending,
    errors,
    refresh,
    choose,
    chooseModel,
  };
}

export type Agents = ReturnType<typeof useAgents>;
