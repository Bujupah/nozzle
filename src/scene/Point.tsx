import { type ThreeEvent, useThree } from "@react-three/fiber";
import { type ReactNode, useMemo, useState } from "react";
import * as THREE from "three";
import type { Mark, MarkKind, MeshBuffers } from "@/lib/types";
import { surfaceAt } from "@/scene/surfaces";

const CLICK_PX = 4;
const BLUE = "#2563ff";

type Props = {
  active: boolean;
  kind: MarkKind;
  mesh: MeshBuffers | null;
  shift: [number, number, number];
  part: string | null;
  onMark: (mark: Mark) => void;
  children: ReactNode;
};

/** Highlights a surface, a part, or a dragged area, and turns a click into a mark. */
export function Point({ active, kind, mesh, shift, part, onMark, children }: Props) {
  const [hover, setHover] = useState<number[] | null>(null);
  const camera = useThree((s) => s.camera);
  const size = useThree((s) => s.size);
  const highlight = useMemo(() => (hover && mesh ? trianglesGeometry(mesh, hover) : null), [hover, mesh]);

  if (!active || !mesh) return children;

  const pick = (e: ThreeEvent<MouseEvent>) => {
    if (e.faceIndex == null) return null;
    if (kind === "part") return allTriangles(mesh);
    if (kind === "area") return areaTriangles(mesh, e, camera, size);
    return surfaceAt(mesh, e.faceIndex)?.triangles ?? [e.faceIndex];
  };

  return (
    <>
      <group
        onPointerMove={(e) => {
          if (kind === "area") return;
          setHover(pick(e));
        }}
        onPointerOut={() => setHover(null)}
        onClick={(e) => {
          if (e.delta > CLICK_PX) return;
          const triangles = pick(e);
          if (!triangles?.length) return;
          e.stopPropagation();
          onMark(markOf(kind, mesh, triangles, part, e.point));
        }}
      >
        {children}
      </group>
      {highlight ? (
        <mesh geometry={highlight} position={shift} raycast={() => null}>
          <meshBasicMaterial color={BLUE} transparent opacity={0.38} depthWrite={false} />
        </mesh>
      ) : null}
    </>
  );
}

function markOf(
  kind: MarkKind,
  mesh: MeshBuffers,
  triangles: number[],
  part: string | null,
  point: THREE.Vector3,
): Mark {
  const surface = kind === "surface" ? surfaceAt(mesh, triangles[0]) : null;
  const box = boxOf(mesh, triangles);
  const label =
    kind === "part"
      ? (part ?? "Part")
      : kind === "area"
        ? "Area"
        : surface && Math.abs(surface.normal[2]) > 0.9
          ? surface.normal[2] > 0 ? "Top" : "Bottom"
          : "Side";
  return {
    kind,
    label: part && kind !== "part" ? `${part}, ${label.toLowerCase()}` : label,
    part,
    centre: surface?.centre ?? [point.x, point.y, point.z],
    normal: surface?.normal ?? null,
    size: [box.max.x - box.min.x, box.max.y - box.min.y, box.max.z - box.min.z],
    picture: snapshot(),
  };
}

function snapshot(): Mark["picture"] {
  const canvas = document.querySelector("canvas");
  if (!(canvas instanceof HTMLCanvasElement)) return null;
  const data = canvas.toDataURL("image/png").split(",")[1];
  return data ? { mime: "image/png", data } : null;
}

function allTriangles(mesh: MeshBuffers): number[] {
  return Array.from({ length: mesh.indices.length / 3 }, (_, i) => i);
}

function areaTriangles(
  mesh: MeshBuffers,
  e: ThreeEvent<MouseEvent>,
  camera: THREE.Camera,
  size: { width: number; height: number },
): number[] {
  const hit = e.point;
  const found: number[] = [];
  const point = new THREE.Vector3();
  for (let t = 0; t < mesh.indices.length / 3; t++) {
    const c = centreOf(mesh, t);
    point.set(c[0], c[1], c[2]).project(camera);
    const dx = ((point.x + 1) / 2) * size.width - e.nativeEvent.offsetX;
    const dy = ((-point.y + 1) / 2) * size.height - e.nativeEvent.offsetY;
    if (dx * dx + dy * dy < 48 * 48 && Math.hypot(c[0] - hit.x, c[1] - hit.y, c[2] - hit.z) < 40) {
      found.push(t);
    }
  }
  return found.length ? found : [e.faceIndex ?? 0];
}

function trianglesGeometry(mesh: MeshBuffers, triangles: number[]): THREE.BufferGeometry {
  const positions: number[] = [];
  for (const t of triangles) {
    for (let k = 0; k < 3; k++) {
      const i = mesh.indices[t * 3 + k] * 3;
      positions.push(mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2]);
    }
  }
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  return geometry;
}

function centreOf(mesh: MeshBuffers, triangle: number): [number, number, number] {
  const sum = [0, 0, 0];
  for (let k = 0; k < 3; k++) {
    const i = mesh.indices[triangle * 3 + k] * 3;
    sum[0] += mesh.positions[i];
    sum[1] += mesh.positions[i + 1];
    sum[2] += mesh.positions[i + 2];
  }
  return [sum[0] / 3, sum[1] / 3, sum[2] / 3];
}

function boxOf(mesh: MeshBuffers, triangles: number[]): THREE.Box3 {
  const box = new THREE.Box3();
  const point = new THREE.Vector3();
  for (const t of triangles) {
    for (let k = 0; k < 3; k++) {
      const i = mesh.indices[t * 3 + k] * 3;
      box.expandByPoint(point.set(mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2]));
    }
  }
  return box;
}
