import { useCallback, useState } from "react";
import { type Attachment, isModel, isPicture, readPicture } from "@/lib/attachments";
import { keepModel } from "@/lib/backend";

/** Pictures and model files waiting to go with the next message. */
export function useAttachments() {
  const [items, setItems] = useState<Attachment[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);

  /** Reads files. Returns the name of a model instead of attaching it when `open` allows that. */
  const add = useCallback(async (files: File[], open: boolean): Promise<string | null> => {
    setError(null);
    setReading(true);
    try {
      const only = files.length === 1 && open;
      for (const file of files) {
        const id = crypto.randomUUID();
        if (isModel(file)) {
          const name = await keepModel(file);
          if (only) return name;
          setItems((all) => [...all, { kind: "model", id, name }]);
        } else if (isPicture(file)) {
          const picture = await readPicture(file);
          setItems((all) => [...all, { kind: "picture", id, name: file.name, picture }]);
        } else {
          throw new Error(`${file.name} is not a picture, 3MF or STL file.`);
        }
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setReading(false);
    }
    return null;
  }, []);

  const remove = useCallback(
    (id: string) => setItems((all) => all.filter((item) => item.id !== id)),
    [],
  );

  const clear = useCallback(() => {
    setItems([]);
    setError(null);
  }, []);

  return { items, error, reading, add, remove, clear };
}

export type Attachments = ReturnType<typeof useAttachments>;
