import { Html, Line } from "@react-three/drei";
import { type ThreeEvent, useThree } from "@react-three/fiber";
import { type ReactNode, useState } from "react";
import * as THREE from "three";
import { mm } from "@/lib/format";

/** A press that moves further than this turned the camera instead. */
const CLICK_PX = 4;
/** Corners this close to the pointer attract it. */
const SNAP_PX = 14;
const AXES = ["x", "y", "z"] as const;

type Props = { active: boolean; planes: THREE.Plane[] | null; children: ReactNode };

/** Lets two points be picked on what it contains, and shows the distance. */
export function Measure({ active, planes, children }: Props) {
  const [points, setPoints] = useState<THREE.Vector3[]>([]);
  const camera = useThree((s) => s.camera);
  const size = useThree((s) => s.size);

  function pick(e: ThreeEvent<MouseEvent>) {
    // A cut-away surface is still hit by the ray, but cannot be seen.
    if (e.delta > CLICK_PX || planes?.some((p) => p.distanceToPoint(e.point) < 0)) return;
    e.stopPropagation();
    const corner = nearestCorner(e, camera, size);
    setPoints((all) => (all.length === 1 ? [all[0], corner] : [corner]));
  }

  if (!active) return children;
  const [a, b] = points;
  return (
    <>
      <group onClick={pick}>{children}</group>
      {points.map((point, i) => (
        <Html key={i} position={point} center zIndexRange={[2, 1]} pointerEvents="none">
          <span className="block size-3 rounded-full border-2 border-white bg-primary shadow-panel" />
        </Html>
      ))}
      {a && b ? (
        <>
          <Line points={[a, b]} color="#12291f" lineWidth={1.5} depthTest={false} renderOrder={2} />
          <Html
            position={a.clone().lerp(b, 0.5)}
            center
            zIndexRange={[4, 3]}
            pointerEvents="none"
          >
            <span className="flex flex-col items-center rounded-lg bg-foreground px-2.5 py-1.5 leading-tight whitespace-nowrap text-background tabular-nums">
              <span className="text-[13px] font-medium">{mm(a.distanceTo(b))} mm</span>
              <span className="flex gap-2 text-[11px] opacity-80">
                {AXES.map((axis) => (
                  <span key={axis}>
                    {axis} {mm(Math.abs(a[axis] - b[axis]))}
                  </span>
                ))}
              </span>
            </span>
          </Html>
        </>
      ) : null}
    </>
  );
}

function nearestCorner(
  e: ThreeEvent<MouseEvent>,
  camera: THREE.Camera,
  size: { width: number; height: number },
): THREE.Vector3 {
  const { face, object, point } = e;
  if (!face || !(object instanceof THREE.Mesh)) return point.clone();
  const onScreen = (p: THREE.Vector3) => {
    const { x, y } = p.clone().project(camera);
    return new THREE.Vector2((x * size.width) / 2, (y * size.height) / 2);
  };
  const pointer = onScreen(point);
  const corners = [face.a, face.b, face.c].map((i) =>
    new THREE.Vector3()
      .fromBufferAttribute(object.geometry.getAttribute("position"), i)
      .applyMatrix4(object.matrixWorld),
  );
  const near = corners
    .map((corner) => ({ corner, away: onScreen(corner).distanceTo(pointer) }))
    .filter(({ away }) => away < SNAP_PX)
    .sort((one, two) => one.away - two.away);
  return near[0]?.corner ?? point.clone();
}
