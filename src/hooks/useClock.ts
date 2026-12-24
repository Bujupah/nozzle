import { useSyncExternalStore } from "react";
import type { Clock } from "@/lib/clock";

export function useClock(clock: Clock): { value: number; playing: boolean } {
  return {
    value: useSyncExternalStore(clock.subscribe, clock.get),
    playing: useSyncExternalStore(clock.subscribe, clock.isPlaying),
  };
}
