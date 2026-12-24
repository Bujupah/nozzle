import { type RefObject, useLayoutEffect, useState } from "react";
import type { Insets } from "@/scene/CameraRig";

const NONE: Insets = { left: 0, right: 0, top: 0, bottom: 0 };

/** How far `inner` stays away from each side of `outer`, in pixels. */
export function useInsets(
  outer: RefObject<HTMLElement | null>,
  inner: RefObject<HTMLElement | null>,
): Insets {
  const [insets, setInsets] = useState(NONE);
  useLayoutEffect(() => {
    if (!outer.current || !inner.current) return;
    const [all, clear] = [outer.current, inner.current];
    const measure = () => {
      const [a, b] = [all.getBoundingClientRect(), clear.getBoundingClientRect()];
      const next = {
        left: b.left - a.left,
        right: a.right - b.right,
        top: b.top - a.top,
        bottom: a.bottom - b.bottom,
      };
      setInsets((now) =>
        now.left === next.left &&
        now.right === next.right &&
        now.top === next.top &&
        now.bottom === next.bottom
          ? now
          : next,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(all);
    observer.observe(clear);
    return () => observer.disconnect();
  }, [inner, outer]);
  return insets;
}
