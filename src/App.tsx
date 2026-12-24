import { FolderOpen, Plus, Settings as SettingsIcon } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { BedMenu } from "@/components/BedMenu";
import { Composer } from "@/components/Composer";
import { DropZone } from "@/components/DropZone";
import { Examples } from "@/components/Examples";
import { HistoryMenu } from "@/components/HistoryMenu";
import { type ExportState, Inspector } from "@/components/Inspector";
import { Settings } from "@/components/Settings";
import { Stage } from "@/components/Stage";
import { Thread } from "@/components/Thread";
import { Button } from "@/components/ui/button";
import { Tip } from "@/components/ui/tooltip";
import { useAgents } from "@/hooks/useAgents";
import { useAttachments } from "@/hooks/useAttachments";
import { useBed } from "@/hooks/useBed";
import { useSession } from "@/hooks/useSession";
import { useShortcuts } from "@/hooks/useShortcuts";
import { useStage } from "@/hooks/useStage";
import { MODEL_TYPES } from "@/lib/attachments";
import { exportMesh } from "@/lib/backend";
import { AGENT_EXAMPLES, RULE_EXAMPLES } from "@/lib/examples";
import { fileName, mm } from "@/lib/format";
import { hasOverlayTitleBar } from "@/lib/platform";
import type { ExportFormat } from "@/lib/types";
import { cn } from "@/lib/utils";

export default function App() {
  const [bed, setBed] = useBed();
  const agents = useAgents();
  const attachments = useAttachments();
  const part = useSession(bed, agents.choice);
  const { session, current, draft, busy, run, select, startNew } = part;
  const { versions } = session;
  const stage = useStage(session.id, versions, current, draft);
  const [exported, setExported] = useState<ExportState>({ status: "idle" });
  const [settings, setSettings] = useState(false);
  const composer = useRef<HTMLTextAreaElement>(null);
  const opener = useRef<HTMLInputElement>(null);
  const started = session.turns.length > 0;
  const selected = current?.attempt ?? null;

  useEffect(() => setExported({ status: "idle" }), [selected, session.id]);

  const { items, add, clear } = attachments;
  const send = useCallback(
    (text: string) => {
      void run({
        text,
        origin: "message",
        pictures: items.flatMap((item) => (item.kind === "picture" ? [item.picture] : [])),
        models: items.flatMap((item) => (item.kind === "model" ? [item.name] : [])),
      });
      clear();
    },
    [clear, items, run],
  );
  const ask = useCallback((text: string) => void run({ text, origin: "message" }), [run]);

  const open = useCallback(
    async (files: File[]) => {
      const name = await add(files, true);
      if (name) void run({ text: `Opened ${name}`, origin: "panel", opened: name });
    },
    [add, run],
  );
  const empty = versions.length === 0 && items.length === 0 && !busy;
  const addFiles = useCallback(
    (files: File[]) => {
      if (files.length === 0) return;
      // On an empty plate there is nothing yet that a model could be added to.
      void (empty ? open(files) : add(files, false));
      composer.current?.focus();
    },
    [add, empty, open],
  );

  const exportPart = useCallback(
    async (format: ExportFormat) => {
      if (!current || busy) return;
      setExported({ status: "saving" });
      try {
        const name = fileName(session.title, current.attempt);
        const path = await exportMesh(current.mesh, format, name);
        setExported(path ? { status: "saved", path } : { status: "idle" });
      } catch (err) {
        setExported({ status: "failed", message: err instanceof Error ? err.message : String(err) });
      }
    },
    [busy, current, session.title],
  );

  const reset = useCallback(() => {
    startNew();
    clear();
    composer.current?.focus();
  }, [clear, startNew]);

  useShortcuts(
    stage,
    useMemo(
      () => ({
        onExport: () => void exportPart("3mf"),
        onNew: reset,
        onOpen: () => !busy && opener.current?.click(),
        onPrompt: () => composer.current?.focus(),
        onStep: (by: number) => {
          const next = versions[versions.findIndex((v) => v.attempt === selected) + by];
          if (next) select(next.attempt);
        },
      }),
      [busy, exportPart, reset, select, selected, versions],
    ),
  );

  const input = (
    <Composer
      ref={composer}
      busy={busy}
      editing={current}
      agents={agents}
      attachments={attachments}
      onFiles={addFiles}
      onSubmit={send}
      onStop={part.stop}
    />
  );

  const header = (
    <header
      data-tauri-drag-region
      className={cn(
        "flex h-12 shrink-0 items-center gap-0.5 px-2",
        hasOverlayTitleBar && "pl-21",
      )}
    >
      <HistoryMenu
        current={session}
        history={part.history}
        busy={busy}
        error={part.storageError}
        onOpen={part.openSession}
        onDelete={(id) => void part.removeSession(id)}
      />
      <span data-tauri-drag-region className={cn("h-full", started && "flex-1")} />
      <Tip label="Settings" shortcut="mod+,">
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={() => setSettings(true)}
          aria-label="Settings"
        >
          <SettingsIcon />
        </Button>
      </Tip>
      <Tip label="Open a 3MF or STL file" shortcut="mod+o">
        <Button
          variant="ghost"
          size="icon-sm"
          disabled={busy}
          onClick={() => opener.current?.click()}
          aria-label="Open a 3MF or STL file"
        >
          <FolderOpen />
        </Button>
      </Tip>
      {started ? (
        <Tip label="New part" shortcut="mod+n">
          <Button
            variant="ghost"
            size="icon-sm"
            disabled={busy}
            onClick={reset}
            aria-label="New part"
          >
            <Plus />
          </Button>
        </Tip>
      ) : null}
      <input
        ref={opener}
        type="file"
        accept={MODEL_TYPES}
        hidden
        onChange={(e) => {
          void open([...(e.target.files ?? [])]);
          e.target.value = "";
        }}
      />
    </header>
  );

  return (
    <DropZone hint="Drop pictures, 3MF or STL files" onFiles={addFiles}>
      <Stage
        stage={stage}
        bed={bed}
        versions={versions}
        selected={selected}
        onSelect={select}
        header={started ? null : header}
        bedMenu={current || draft ? null : <BedMenu bed={bed} onChange={setBed} />}
        left={
          started ? (
            <section
              className="flex w-90 shrink-0 flex-col rounded-2xl bg-card shadow-panel"
              aria-label="Conversation"
            >
              {header}
              <Thread
                turns={session.turns}
                versions={versions}
                selected={selected}
                busy={busy}
                suggestAgent={!agents.agent && (agents.agents?.length ?? 0) > 0}
                onSelect={(attempt) => {
                  stage.stopComparing();
                  select(attempt);
                }}
                onSend={ask}
                onRetry={({ text, pictures, models }) =>
                  void run({ text, origin: "message", pictures, models })
                }
              />
              <div className="px-3 pb-3">{input}</div>
            </section>
          ) : null
        }
        right={
          current ? (
            <Inspector
              version={current}
              stage={stage}
              bed={bed}
              onBed={setBed}
              busy={busy}
              exported={exported}
              agentName={agents.agent?.name ?? null}
              onAsk={ask}
              onParam={(param, value) =>
                void run({
                  text: `${param.label} set to ${mm(value)} ${param.unit}`.trim(),
                  origin: "panel",
                  params: { [param.key]: value },
                })
              }
              onColor={(color, value) =>
                void run({
                  text: `${color.label} set to ${value}`,
                  origin: "panel",
                  colors: { [color.key]: value },
                })
              }
              onFix={(label) => void run({ text: label, origin: "panel", fix: true })}
              onExport={(format) => void exportPart(format)}
            />
          ) : null
        }
      >
        {started ? null : (
          <div className="flex flex-col gap-4">
            <h1 className="text-center text-[28px] leading-tight font-semibold tracking-[-0.01em]">
              What do you want to print?
            </h1>
            {input}
            <Examples
              examples={agents.agent ? AGENT_EXAMPLES : RULE_EXAMPLES}
              onChoose={send}
            />
          </div>
        )}
      </Stage>
      <Settings open={settings} onOpenChange={setSettings} onChanged={() => void agents.refresh()} />
    </DropZone>
  );
}
