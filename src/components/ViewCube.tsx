import { House, Maximize } from "lucide-react";
import { useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import { Tip } from "@/components/ui/tooltip";
import type { Turning } from "@/hooks/useStage";
import { sentence } from "@/lib/format";
import { VIEWS, type View } from "@/lib/types";

const SIZE = 52;

type Vector = [number, number, number];

/** Which way each face points, and which way is up on it. */
const FACES: Array<{ view: View; out: Vector; up: Vector }> = [
  { view: "top", out: [0, 0, 1], up: [0, 1, 0] },
  { view: "bottom", out: [0, 0, -1], up: [0, -1, 0] },
  { view: "front", out: [0, -1, 0], up: [0, 0, 1] },
  { view: "back", out: [0, 1, 0], up: [0, 0, 1] },
  { view: "right", out: [1, 0, 0], up: [0, 0, 1] },
  { view: "left", out: [-1, 0, 0], up: [0, 0, 1] },
];

/** CSS counts Y downwards, the plate upwards. */
function facePlacement({ out: [x, y, z], up: [a, b, c] }: { out: Vector; up: Vector }): string {
  const right = [b * z - c * y, c * x - a * z, a * y - b * x];
  const half = SIZE / 2;
  return `matrix3d(${[
    ...[right[0], -right[1], right[2], 0],
    ...[-a, b, -c, 0],
    ...[x, -y, z, 0],
    ...[x * half, -y * half, z * half, 1],
  ].join()})`;
}

type Props = {
  turning: Turning;
  onView: (view: View) => void;
  onFit: () => void;
};

/** Shows how the camera is turned. Pressing a side looks at the part from there. */
export function ViewCube({ turning, onView, onFit }: Props) {
  const cube = useRef<HTMLDivElement>(null);
  useEffect(
    () =>
      turning.follow(({ elements: e }) => {
        if (!cube.current) return;
        cube.current.style.transform = `matrix3d(${[
          ...[e[0], -e[1], e[2], 0],
          ...[-e[4], e[5], -e[6], 0],
          ...[e[8], -e[9], e[10], 0],
          ...[0, 0, 0, 1],
        ].join()})`;
      }),
    [turning],
  );

  return (
    <div className="flex flex-col items-center gap-1" role="group" aria-label="Camera">
      <div className="flex size-24 items-center justify-center">
        <div ref={cube} className="relative transform-3d" style={{ width: SIZE, height: SIZE }}>
          {FACES.map((face) => (
            <button
              key={face.view}
              type="button"
              // Half of the sides face away, so the number keys serve the keyboard.
              tabIndex={-1}
              onClick={() => onView(face.view)}
              title={`${sentence(face.view)} view (${VIEWS.indexOf(face.view) + 1})`}
              className="absolute inset-0 rounded-[7px] border-2 border-[#b9d3c9] bg-white text-[11px] font-medium text-muted-foreground backface-hidden hover:bg-plate hover:text-foreground"
              style={{ transform: facePlacement(face) }}
            >
              {sentence(face.view)}
            </button>
          ))}
        </div>
      </div>
      <div className="flex gap-0.5 text-foreground/80 [&_button:hover]:bg-white/60">
        <Tip label="Angled view" shortcut="1">
          <Button variant="ghost" size="icon-sm" aria-label="Angled view" onClick={() => onView("iso")}>
            <House className="size-3.5" />
          </Button>
        </Tip>
        <Tip label="Fit to view" shortcut="f">
          <Button variant="ghost" size="icon-sm" aria-label="Fit to view" onClick={onFit}>
            <Maximize className="size-3.5" />
          </Button>
        </Tip>
      </div>
    </div>
  );
}
