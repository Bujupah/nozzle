import { Box, ImagePlus, LoaderCircle, Plus, Square } from "lucide-react";
import { type Ref, useRef, useState } from "react";
import { AgentMenu } from "@/components/AgentMenu";
import { AttachmentList } from "@/components/Attachments";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Textarea } from "@/components/ui/textarea";
import type { Agents } from "@/hooks/useAgents";
import type { Attachments } from "@/hooks/useAttachments";
import { MODEL_TYPES, PICTURE_TYPES } from "@/lib/attachments";
import type { Mark, Version } from "@/lib/types";

type Props = {
  ref?: Ref<HTMLTextAreaElement>;
  busy: boolean;
  editing: Version | null;
  agents: Agents;
  attachments: Attachments;
  onFiles: (files: File[]) => void;
  onSubmit: (text: string) => void;
  onStop: () => void;
  marks: Mark[];
  onRemoveMark: (index: number) => void;
};

export function Composer(props: Props) {
  const { ref, busy, editing, agents, attachments, onFiles, onSubmit, onStop, marks, onRemoveMark } =
    props;
  const { items, error, reading, remove } = attachments;
  const [text, setText] = useState("");
  const picker = useRef<HTMLInputElement>(null);
  // The built-in rules only read words.
  const needsAgent = (items.length > 0 || marks.length > 0) && !agents.agent;
  const ready = text.trim() !== "" && !busy && !reading && !needsAgent;

  function submit() {
    if (!ready) return;
    onSubmit(text.trim());
    setText("");
  }

  function pick(types: string) {
    if (!picker.current) return;
    picker.current.accept = types;
    picker.current.click();
  }

  return (
    <form
      className="rounded-2xl border border-input bg-card transition-[border-color,box-shadow] duration-150 focus-within:border-primary focus-within:ring-3 focus-within:ring-primary/12"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <input
        ref={picker}
        type="file"
        multiple
        hidden
        onChange={(e) => {
          onFiles([...(e.target.files ?? [])]);
          e.target.value = "";
        }}
      />
      {items.length > 0 ? <AttachmentList items={items} onRemove={remove} /> : null}
      {marks.length > 0 ? (
        <div className="flex flex-wrap gap-1.5 px-3 pt-2">
          {marks.map((mark, i) => (
            <button
              key={`${mark.label}-${i}`}
              type="button"
              className="rounded-full bg-muted px-2.5 py-0.5 text-xs"
              onClick={() => onRemoveMark(i)}
            >
              {mark.label}
            </button>
          ))}
        </div>
      ) : null}
      <Textarea
        ref={ref}
        autoFocus
        rows={1}
        value={text}
        aria-label={editing ? "Describe a change" : "Describe a part"}
        placeholder={placeholder(editing, agents.agent !== null, items.length > 0)}
        className="max-h-40 min-h-12 resize-none border-0 bg-transparent px-4 pt-3.5 pb-1 text-[15px] shadow-none md:text-[15px] focus-visible:ring-0"
        onChange={(e) => setText(e.target.value)}
        onPaste={(e) => {
          if (e.clipboardData.files.length === 0) return;
          e.preventDefault();
          onFiles([...e.clipboardData.files]);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            submit();
          }
        }}
      />
      {error || needsAgent ? (
        <p
          className={
            error
              ? "px-4 pb-1.5 text-[13px] leading-snug text-destructive"
              : "px-4 pb-1.5 text-[13px] leading-snug text-muted-foreground"
          }
          role="alert"
        >
          {error ?? "Only an agent can use attachments or a pointed place. Choose one below."}
        </p>
      ) : null}
      <div className="flex h-12 items-center gap-1 px-2 pb-2">
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label="Add files"
                className="text-muted-foreground"
              />
            }
          >
            {reading ? <LoaderCircle className="animate-spin" /> : <Plus />}
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" side="top" className="w-52">
            <DropdownMenuItem onClick={() => pick(PICTURE_TYPES)}>
              <ImagePlus />
              Add pictures
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => pick(MODEL_TYPES)}>
              <Box />
              Add a 3MF or STL file
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <div className="ml-auto flex min-w-0 items-center gap-1">
          <AgentMenu agents={agents} disabled={busy} />
          {busy ? (
            <Button type="button" size="icon" onClick={onStop} aria-label="Stop" title="Stop">
              <Square className="size-3.5 fill-current" />
            </Button>
          ) : (
            <Button type="submit" disabled={!ready}>
              {editing ? "Change" : "Make it"}
            </Button>
          )}
        </div>
      </div>
    </form>
  );
}

function placeholder(editing: Version | null, withAgent: boolean, attached: boolean): string {
  if (attached) return "Say what to make from it";
  if (editing) return `Describe a change to v${editing.attempt}, or a new part`;
  return withAgent ? "Describe any part you can print" : "Describe a part, with sizes in mm";
}
