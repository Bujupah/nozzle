import { Box, X } from "lucide-react";
import { type Attachment, pictureUrl } from "@/lib/attachments";
import type { Picture } from "@/lib/types";

/** What goes along with the message being written. */
export function AttachmentList({
  items,
  onRemove,
}: {
  items: Attachment[];
  onRemove: (id: string) => void;
}) {
  return (
    <ul className="flex flex-wrap gap-2 px-3 pt-3" aria-label="Attachments">
      {items.map((item) => (
        <li key={item.id} className="group relative">
          {item.kind === "picture" ? (
            <img
              src={pictureUrl(item.picture)}
              alt={item.name}
              title={item.name}
              className="size-14 rounded-lg object-cover ring-1 ring-foreground/10"
            />
          ) : (
            <ModelName name={item.name} />
          )}
          <button
            type="button"
            aria-label={`Remove ${item.name}`}
            onClick={() => onRemove(item.id)}
            className="absolute -top-1.5 -right-1.5 flex size-5 items-center justify-center rounded-full bg-foreground text-background opacity-0 transition-opacity outline-none group-hover:opacity-100 focus-visible:opacity-100 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <X className="size-3" />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** What went along with a message that was sent. */
export function SentAttachments({ pictures, models }: { pictures: Picture[]; models: string[] }) {
  if (pictures.length === 0 && models.length === 0) return null;
  return (
    <div className="flex max-w-[88%] flex-wrap justify-end gap-1.5 self-end">
      {pictures.map((picture, i) => (
        <img
          key={i}
          src={pictureUrl(picture)}
          alt={`Attached picture ${i + 1}`}
          className="max-h-32 max-w-40 rounded-lg object-cover ring-1 ring-foreground/10"
        />
      ))}
      {models.map((name) => (
        <ModelName key={name} name={name} />
      ))}
    </div>
  );
}

function ModelName({ name }: { name: string }) {
  return (
    <span className="flex h-9 max-w-52 items-center gap-2 rounded-lg bg-muted px-2.5 text-[13px]">
      <Box className="size-4 shrink-0 text-muted-foreground" />
      <span className="truncate" title={name}>
        {name}
      </span>
    </span>
  );
}
