import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@ui-sdk/react/dialog";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Field, PasswordField } from "@/components/ui/password-input";
import {
  forgetClient,
  forgetConnection,
  listClients,
  listConnections,
  listPresets,
  modelChecks,
  saveClient,
  saveConnection,
  setModelChecks,
} from "@/lib/backend";
import type { AcpClient, ConnectionInfo, Preset, Protocol } from "@/lib/types";

const CUSTOM: Preset = {
  id: "custom",
  name: "OpenAI-compatible",
  protocol: "openai",
  base: "https://",
  needs_key: true,
};

/** Adds model services that write parts with an API key. */
export function Settings({
  open,
  onOpenChange,
  onChanged,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChanged: () => void;
}) {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [connections, setConnections] = useState<ConnectionInfo[]>([]);
  const [checks, setChecks] = useState(3);
  const [preset, setPreset] = useState("openai");
  const [name, setName] = useState("OpenAI");
  const [base, setBase] = useState("https://api.openai.com/v1");
  const [protocol, setProtocol] = useState<Protocol>("openai");
  const [needsKey, setNeedsKey] = useState(true);
  const [key, setKey] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [clients, setClients] = useState<AcpClient[]>([]);
  const [clientName, setClientName] = useState("");
  const [clientCommand, setClientCommand] = useState("");
  const [checking, setChecking] = useState(false);
  const [clientError, setClientError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    void Promise.all([listPresets(), listConnections(), listClients(), modelChecks()])
      .then(([found, saved, added, count]) => {
        setPresets(found);
        setConnections(saved);
        setClients(added);
        setChecks(count);
        localStorage.setItem("nozzle.checks", String(count));
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  }, [open]);

  const choosePreset = (id: string) => {
    const chosen = [...presets, CUSTOM].find((item) => item.id === id) ?? CUSTOM;
    setPreset(chosen.id);
    setName(chosen.name);
    setBase(chosen.base);
    setProtocol(chosen.protocol);
    setNeedsKey(chosen.needs_key);
    setEditing(null);
    setKey("");
  };

  const edit = (connection: ConnectionInfo) => {
    setEditing(connection.id);
    setPreset(connection.preset);
    setName(connection.name);
    setBase(connection.base);
    setProtocol(connection.protocol);
    setNeedsKey(connection.needs_key);
    setKey("");
    setError(null);
  };

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await saveConnection({
        id: editing,
        name,
        preset,
        protocol,
        base,
        needs_key: needsKey,
        key: key.trim() === "" ? null : key.trim(),
      });
      setKey("");
      setConnections(await listConnections());
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const remove = async (id: string) => {
    setError(null);
    try {
      await forgetConnection(id);
      setConnections(await listConnections());
      if (editing === id) choosePreset(preset);
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const addClient = async () => {
    setChecking(true);
    setClientError(null);
    try {
      await saveClient({ name: clientName, command: clientCommand });
      setClientName("");
      setClientCommand("");
      setClients(await listClients());
      onChanged();
    } catch (err) {
      setClientError(err instanceof Error ? err.message : String(err));
    } finally {
      setChecking(false);
    }
  };

  const removeClient = async (id: string) => {
    setError(null);
    try {
      await forgetClient(id);
      setClients(await listClients());
      onChanged();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const changeChecks = async (count: number) => {
    setChecks(count);
    localStorage.setItem("nozzle.checks", String(count));
    try {
      await setModelChecks(count);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogBackdrop className="fixed inset-0 bg-black/20" />
      <DialogContent className="fixed top-1/2 left-1/2 z-50 flex max-h-[min(40rem,calc(100svh-2rem))] w-[min(32rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col gap-4 overflow-auto rounded-2xl bg-card p-5 shadow-panel outline-none">
        <div>
          <DialogTitle className="text-lg font-semibold">Settings</DialogTitle>
          <DialogDescription className="mt-1 text-[13px] text-muted-foreground">
            Add a model with an API key, or another ACP client by its command. The key stays in the system keychain.
          </DialogDescription>
        </div>

        {connections.length > 0 ? (
          <ul className="flex flex-col gap-1">
            {connections.map((connection) => (
              <li
                key={connection.id}
                className="flex items-center gap-2 rounded-xl bg-muted/60 px-3 py-2"
              >
                <button type="button" className="min-w-0 flex-1 text-left" onClick={() => edit(connection)}>
                  <span className="block truncate text-sm font-medium">{connection.name}</span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {connection.has_key || !connection.needs_key ? connection.base : "Needs an API key"}
                  </span>
                </button>
                <Button type="button" variant="ghost" size="sm" onClick={() => void remove(connection.id)}>
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        ) : null}

        <div className="flex flex-col gap-3">
          <Field label="Service">
            <select
              className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
              value={preset}
              onChange={(e) => choosePreset(e.target.value)}
            >
              {[...presets, CUSTOM].map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Name">
            <Input value={name} onChange={(e) => setName(e.target.value)} />
          </Field>
          <Field label="Address">
            <Input value={base} onChange={(e) => setBase(e.target.value)} spellCheck={false} />
          </Field>
          {preset === "custom" ? (
            <Field label="Protocol">
              <select
                className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm outline-none"
                value={protocol}
                onChange={(e) => setProtocol(e.target.value as Protocol)}
              >
                <option value="openai">OpenAI-compatible</option>
                <option value="anthropic">Anthropic</option>
              </select>
            </Field>
          ) : null}
          {needsKey || preset === "custom" ? (
            <Field label={editing ? "New API key" : "API key"}>
              <PasswordField
                value={key}
                onChange={setKey}
                placeholder={editing ? "Leave blank to keep the saved key" : "Paste the key"}
              />
            </Field>
          ) : null}
          {preset === "custom" ? (
            <label className="flex items-center gap-2 text-[13px]">
              <input
                type="checkbox"
                checked={needsKey}
                onChange={(e) => setNeedsKey(e.target.checked)}
              />
              This service needs a key
            </label>
          ) : null}
          <Button type="button" disabled={saving} onClick={() => void save()}>
            {editing ? "Save connection" : "Add connection"}
          </Button>
        </div>

        <div className="flex flex-col gap-3 border-t border-border pt-4">
          <div>
            <p className="text-sm font-medium">ACP client</p>
            <p className="mt-1 text-[13px] text-muted-foreground">
              Add another agent by the command that starts it, for example gemini --acp. Nozzle checks the command and its models before saving it.
            </p>
          </div>
          {clients.length > 0 ? (
            <ul className="flex flex-col gap-1">
              {clients.map((client) => (
                <li key={client.id} className="flex items-center gap-2 rounded-xl bg-muted/60 px-3 py-2">
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium">{client.name}</span>
                    <span className="block truncate text-xs text-muted-foreground">{client.command}</span>
                  </span>
                  <Button type="button" variant="ghost" size="sm" onClick={() => void removeClient(client.id)}>
                    Remove
                  </Button>
                </li>
              ))}
            </ul>
          ) : null}
          <Field label="Name">
            <Input
              value={clientName}
              onChange={(e) => setClientName(e.target.value)}
              placeholder="Optional"
            />
          </Field>
          <Field label="Command">
            <Input
              value={clientCommand}
              onChange={(e) => setClientCommand(e.target.value)}
              placeholder="gemini --acp"
              spellCheck={false}
            />
          </Field>
          <Button type="button" disabled={checking} onClick={() => void addClient()}>
            {checking ? "Checking" : "Add ACP client"}
          </Button>
        </div>

        <Field label="How many times a model may revise its part">
          <select
            className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm outline-none"
            value={checks}
            onChange={(e) => void changeChecks(Number(e.target.value))}
          >
            <option value={1}>Once</option>
            <option value={2}>Twice</option>
            <option value={3}>Three times</option>
          </select>
        </Field>

        {error ? (
          <p className="text-[13px] text-destructive" role="alert">
            {error}
          </p>
        ) : null}

        <DialogClose className="self-end text-sm text-muted-foreground hover:text-foreground">
          Done
        </DialogClose>
      </DialogContent>

      <Dialog open={clientError !== null} onOpenChange={(open) => !open && setClientError(null)}>
        <DialogBackdrop className="fixed inset-0 z-50 bg-black/20" />
        <DialogContent className="fixed top-1/2 left-1/2 z-50 flex w-[min(28rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 flex-col gap-3 rounded-2xl bg-card p-5 shadow-panel outline-none">
          <DialogTitle className="text-lg font-semibold">This ACP client was not added</DialogTitle>
          <DialogDescription className="text-[13px] leading-relaxed text-muted-foreground">
            {clientError}
          </DialogDescription>
          <DialogClose className="self-end text-sm text-muted-foreground hover:text-foreground">
            Close
          </DialogClose>
        </DialogContent>
      </Dialog>
    </Dialog>
  );
}
