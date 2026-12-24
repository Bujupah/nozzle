import type { Picture } from "@/lib/types";

/** Larger pictures cost an agent more to read without showing it more. */
const MAX_SIDE = 1568;

export const PICTURE_TYPES = "image/png,image/jpeg,image/webp,image/gif,image/heic";
export const MODEL_TYPES = ".3mf,.stl";

export type Attachment =
  | { kind: "picture"; id: string; name: string; picture: Picture }
  | { kind: "model"; id: string; name: string };

export const isPicture = (file: File) => file.type.startsWith("image/");
export const isModel = (file: File) => /\.(3mf|stl)$/i.test(file.name);

export const pictureUrl = ({ mime, data }: Picture) => `data:${mime};base64,${data}`;

/** Shrinks a picture and gives it a format that every agent accepts. */
export async function readPicture(file: File): Promise<Picture> {
  const url = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const scale = Math.min(1, MAX_SIDE / Math.max(image.naturalWidth, image.naturalHeight));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("no canvas");
    context.fillStyle = "#fff";
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return { mime: "image/jpeg", data: canvas.toDataURL("image/jpeg", 0.88).split(",")[1] };
  } catch {
    throw new Error(`${file.name || "This picture"} could not be read.`);
  } finally {
    URL.revokeObjectURL(url);
  }
}
