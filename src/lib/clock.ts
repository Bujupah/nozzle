/** What happens at the end: play back to the start, begin again, or stay. */
export type AtEnd = "back" | "again" | "stop";

export type Clock = {
  get: () => number;
  isPlaying: () => boolean;
  set: (value: number) => void;
  toggle: () => void;
  subscribe: (listener: () => void) => () => void;
};

/**
 * A value from 0 to 1 that can play by itself. It lives outside React, so the
 * 3D view follows it on every frame without rendering the window again.
 */
export function createClock(start: number, seconds = 1, atEnd: AtEnd = "stop"): Clock {
  const listeners = new Set<() => void>();
  let value = start;
  let direction = 1;
  let frame = 0;
  let last = 0;

  const tell = () => {
    for (const listener of listeners) listener();
  };
  const pause = () => {
    cancelAnimationFrame(frame);
    frame = 0;
  };
  const tick = (now: number) => {
    const next = value + (direction * (now - last)) / 1000 / seconds;
    last = now;
    value = Math.min(1, Math.max(0, next));
    frame = requestAnimationFrame(tick);
    if (next >= 1) {
      if (atEnd === "back") direction = -1;
      else if (atEnd === "again") value = next % 1;
      else pause();
    } else if (next <= 0) {
      direction = 1;
    }
    tell();
  };

  return {
    get: () => value,
    isPlaying: () => frame !== 0,
    set: (next) => {
      pause();
      value = next;
      tell();
    },
    toggle: () => {
      if (frame) {
        pause();
      } else {
        if (atEnd === "stop" && value >= 1) value = 0;
        last = performance.now();
        frame = requestAnimationFrame(tick);
      }
      tell();
    },
    subscribe: (listener) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) pause();
      };
    },
  };
}
