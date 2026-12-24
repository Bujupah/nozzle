import { useEffect, useState } from "react";
import type { Bed } from "@/lib/types";

const KEY = "nozzle.bed";
const DEFAULT_BED: Bed = { x: 220, y: 220, z: 250 };

function load(): Bed {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null") as Bed | null;
    if (saved && saved.x > 0 && saved.y > 0 && saved.z > 0) return saved;
  } catch {
    // A damaged entry falls back to the default bed.
  }
  return DEFAULT_BED;
}

export function useBed() {
  const [bed, setBed] = useState(load);
  useEffect(() => localStorage.setItem(KEY, JSON.stringify(bed)), [bed]);
  return [bed, setBed] as const;
}
