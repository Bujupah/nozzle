import { type ReactNode, useEffect, useState } from "react";

const hasFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") ?? false;

/** Takes files dropped anywhere in the window. */
export function DropZone({
  hint,
  onFiles,
  children,
}: {
  hint: string;
  onFiles: (files: File[]) => void;
  children: ReactNode;
}) {
  const [over, setOver] = useState(false);

  useEffect(() => {
    function onOver(e: DragEvent) {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setOver(true);
    }
    function onLeave(e: DragEvent) {
      // Only leaving the window has nothing to go to.
      if (e.relatedTarget === null) setOver(false);
    }
    function onDrop(e: DragEvent) {
      if (!hasFiles(e)) return;
      e.preventDefault();
      setOver(false);
      onFiles([...(e.dataTransfer?.files ?? [])]);
    }
    window.addEventListener("dragover", onOver);
    window.addEventListener("dragleave", onLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("dragover", onOver);
      window.removeEventListener("dragleave", onLeave);
      window.removeEventListener("drop", onDrop);
    };
  }, [onFiles]);

  return (
    <>
      {children}
      {over ? (
        <div className="pointer-events-none fixed inset-3 z-50 flex items-center justify-center rounded-2xl border-3 border-dashed border-primary bg-room/90">
          <p className="text-xl font-semibold">{hint}</p>
        </div>
      ) : null}
    </>
  );
}
