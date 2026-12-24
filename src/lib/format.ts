import type { Bounds } from "@/lib/types";

const PLA_G_PER_CM3 = 1.24;

export function mm(value: number): string {
  return String(Math.round(value * 100) / 100);
}

/** A measured length; the mesh is not accurate past 0.1 mm on larger parts. */
export function measured(value: number): string {
  return `${value < 10 ? mm(value) : mm(Math.round(value * 10) / 10)} mm`;
}

export function dimensions(size: Bounds["size"]): string {
  return `${mm(size.x)} × ${mm(size.y)} × ${mm(size.z)} mm`;
}

export function volume(mm3: number): string {
  return mm3 < 1000 ? `${mm3.toFixed(0)} mm³` : `${(mm3 / 1000).toFixed(1)} cm³`;
}

/** Weight at 100% infill, so it is an upper bound. */
export function plaWeight(mm3: number): string {
  const grams = (mm3 / 1000) * PLA_G_PER_CM3;
  return `${grams < 10 ? grams.toFixed(1) : grams.toFixed(0)} g`;
}

export function bytes(value: number): string {
  return value < 1024 ? `${value} B` : `${(value / 1024).toFixed(1)} KB`;
}

export function sentence(text: string): string {
  return text ? text[0].toUpperCase() + text.slice(1) : text;
}

export function plural(count: number, noun: string): string {
  return `${count.toLocaleString("en")} ${noun}${count === 1 ? "" : "s"}`;
}

export function fileName(title: string, attempt: number): string {
  const slug = title
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 48)
    .replace(/-+$/, "");
  return `${slug || "part"}-v${attempt}`;
}
