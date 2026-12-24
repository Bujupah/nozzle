import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type {
  AcpClient,
  AcpClientDraft,
  AgentInfo,
  AgentModels,
  CheckedClient,
  ConnectionDraft,
  ConnectionInfo,
  ExportFormat,
  Preset,
  HarnessEvent,
  JobRequest,
  MeshBuffers,
} from "@/lib/types";

export const isDesktop = isTauri();

async function post(route: string, body: unknown): Promise<Response> {
  if (!import.meta.env.DEV) throw new Error("This needs the Nozzle desktop app.");
  const response = await fetch(`/__nozzle/${route}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error(await response.text());
  return response;
}

async function call<T>(command: string, route: string, args: Record<string, string>): Promise<T> {
  if (isDesktop) return invoke<T>(command, args);
  return (await post(route, args)).json() as Promise<T>;
}

export const listAgents = () => call<AgentInfo[]>("list_agents", "agents", {});
export const agentModels = (id: string) => call<AgentModels>("agent_models", "models", { id });
export const setUpAgent = (id: string) => call<null>("set_up_agent", "set-up", { id });
export const listPresets = () => call<Preset[]>("list_presets", "presets", {});
export const listConnections = () => call<ConnectionInfo[]>("list_connections", "connections", {});
export const forgetConnection = (id: string) => call<null>("forget_connection", "forget-connection", { id });
export const modelChecks = () => call<number>("model_checks", "checks", {});
export async function setModelChecks(checks: number): Promise<number> {
  if (isDesktop) return invoke<number>("set_model_checks", { checks });
  return (await post("set-checks", { checks })).json() as Promise<number>;
}

export async function saveConnection(draft: ConnectionDraft): Promise<ConnectionInfo> {
  if (isDesktop) return invoke<ConnectionInfo>("save_connection", { draft });
  return (await post("save-connection", draft)).json() as Promise<ConnectionInfo>;
}
export const listClients = () => call<AcpClient[]>("list_clients", "clients", {});
export const forgetClient = (id: string) => call<null>("forget_client", "forget-client", { id });
export async function saveClient(draft: AcpClientDraft): Promise<CheckedClient> {
  if (isDesktop) return invoke<CheckedClient>("save_client", { draft });
  return (await post("save-client", draft)).json() as Promise<CheckedClient>;
}
export const stopHarness = () => call<null>("stop_harness", "stop", {});

/** Keeps a copy of a model file for parts to import. Returns the name it got. */
export async function keepModel(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const headers = { "file-name": encodeURIComponent(file.name) };
  if (isDesktop) return invoke<string>("keep_model", bytes, { headers });
  if (!import.meta.env.DEV) throw new Error("This needs the Nozzle desktop app.");
  const response = await fetch("/__nozzle/keep", { method: "POST", headers, body: bytes });
  if (!response.ok) throw new Error(await response.text());
  return response.json() as Promise<string>;
}

export async function runHarness(
  request: JobRequest,
  onEvent: (event: HarnessEvent) => void,
): Promise<void> {
  if (isDesktop) {
    const channel = new Channel<HarnessEvent>();
    channel.onmessage = onEvent;
    await invoke("run_harness", { request, onEvent: channel });
    return;
  }
  const response = await post("run", { ...request, out_dir: "nozzle-dev-parts" });
  if (!response.body) return;
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    const lines = (rest + value).split("\n");
    rest = lines.pop() ?? "";
    for (const line of lines) onEvent(JSON.parse(line) as HarnessEvent);
  }
}

/** Returns the saved path, or null when the user cancels the dialog. */
export async function exportMesh(
  mesh: MeshBuffers,
  format: ExportFormat,
  name: string,
): Promise<string | null> {
  if (!isDesktop) throw new Error("Saving files needs the Nozzle desktop app.");
  return invoke<string | null>("export_mesh", { mesh, format, name });
}

export async function revealPath(path: string): Promise<void> {
  await invoke("reveal_path", { path });
}

export async function exportSource(source: string, name: string): Promise<string | null> {
  if (!isDesktop) throw new Error("Saving files needs the Nozzle desktop app.");
  return invoke<string | null>("export_source", { source, name });
}
