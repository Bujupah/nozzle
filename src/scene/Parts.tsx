import { Html } from "@react-three/drei";
import { useThree } from "@react-three/fiber";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type * as THREE from "three";
import type { Clock } from "@/lib/clock";
import type { Assembly, AssemblyPart, MeshBuffers, Version } from "@/lib/types";
import { type Layout, meshBounds, pose } from "@/scene/layout";
import { edgesOf, partGeometry, partMaterial } from "@/scene/partGeometry";

/** Frees what a geometry or material holds on the graphics card when it is replaced. */
function useDisposed<T extends { dispose: () => void } | null>(thing: T): T {
  useEffect(() => () => thing?.dispose(), [thing]);
  return thing;
}

function Edges({ geometry }: { geometry: THREE.BufferGeometry | null }) {
  return geometry ? (
    <lineSegments geometry={geometry} raycast={() => null}>
      <lineBasicMaterial color="#2b1c05" transparent opacity={0.38} />
    </lineSegments>
  ) : null;
}

type PrintProps = {
  version: Version;
  x: number;
  overhang: boolean;
  planes: THREE.Plane[] | null;
  labelled: boolean;
};

/** A version as it lies on the plate for printing. */
export function PrintPart({ version, x, overhang, planes, labelled }: PrintProps) {
  const { min, max, size } = version.report.bounds;
  const shift = useMemo(
    (): [number, number, number] => [-(min.x + max.x) / 2, -(min.y + max.y) / 2, -min.z],
    [min, max],
  );
  const solid = useDisposed(useMemo(() => partGeometry(version.mesh, shift), [version, shift]));
  const edges = useDisposed(useMemo(() => edgesOf(version.mesh, shift), [version, shift]));
  const material = useDisposed(useMemo(() => partMaterial({ overhang, layers: true, planes }), [overhang, planes]));

  return (
    <group position={[x, 0, 0]}>
      <mesh geometry={solid} material={material} castShadow receiveShadow />
      {planes ? null : <Edges geometry={edges} />}
      {labelled ? (
        <Html position={[0, -size.y / 2, 0]} center zIndexRange={[1, 0]} pointerEvents="none">
          <span className="mt-8 block rounded-lg bg-background px-2 py-0.5 text-xs font-medium shadow-panel whitespace-nowrap">
            v{version.attempt}
          </span>
        </Html>
      ) : null}
    </group>
  );
}

type DraftProps = {
  mesh: MeshBuffers;
  assembled: boolean;
  overhang: boolean;
  planes: THREE.Plane[] | null;
};

/** A part as far as it has been written, shown in place of the finished version. */
export function DraftPart({ mesh, assembled, overhang, planes }: DraftProps) {
  const { min, max } = meshBounds(mesh);
  const shift = useMemo((): [number, number, number] => {
    const z = assembled ? 0 : -min.z;
    return [-(min.x + max.x) / 2, -(min.y + max.y) / 2, z];
  }, [assembled, min, max]);
  const solid = useDisposed(useMemo(() => partGeometry(mesh, shift), [mesh, shift]));
  const edges = useDisposed(useMemo(() => edgesOf(mesh, shift), [mesh, shift]));
  const material = useDisposed(
    useMemo(() => partMaterial({ overhang, layers: true, planes }), [overhang, planes]),
  );

  return (
    <group>
      <mesh geometry={solid} material={material} castShadow receiveShadow />
      {planes ? null : <Edges geometry={edges} />}
    </group>
  );
}

type AssemblyProps = {
  assembly: Assembly;
  layout: Layout;
  hidden: ReadonlySet<number>;
  motion: Clock;
  apart: Clock;
  planes: THREE.Plane[] | null;
};

/** The parts put together, following the motion and the exploded view. */
export function AssembledParts({ assembly, layout, hidden, motion, apart, planes }: AssemblyProps) {
  return assembly.parts.map((part, i) =>
    hidden.has(i) ? null : (
      <MovingPart
        key={part.name}
        part={part}
        shift={layout.shift}
        away={layout.apart[i]}
        clashes={assembly.clashes.filter((c) => c.parts.includes(i))}
        motion={motion}
        apart={apart}
        planes={planes}
      />
    ),
  );
}

type MovingProps = Pick<AssemblyProps, "motion" | "apart" | "planes"> & {
  part: AssemblyPart;
  shift: THREE.Vector3;
  away: THREE.Vector3;
  clashes: Assembly["clashes"];
};

function MovingPart({ part, shift, away, clashes, motion, apart, planes }: MovingProps) {
  const group = useRef<THREE.Group>(null);
  const solid = useRef<THREE.Mesh>(null);
  const invalidate = useThree((s) => s.invalidate);
  const shapes = useMemo(
    () => (part.shapes.length ? part.shapes : [part.mesh]).map((mesh) => partGeometry(mesh)),
    [part],
  );
  useEffect(() => () => shapes.forEach((shape) => shape.dispose()), [shapes]);
  const flexible = shapes.length > 1;
  const edges = useDisposed(useMemo(() => (flexible ? null : edgesOf(part.mesh)), [flexible, part]));
  const material = useDisposed(useMemo(() => partMaterial({ overhang: false, layers: false, planes }), [planes]));

  const follow = useCallback(() => {
    if (!group.current || !solid.current) return;
    const [time, distance] = [motion.get(), apart.get()];
    const move = shift.clone().addScaledVector(away, distance);
    pose(group.current, part, time, move);
    solid.current.geometry = shapes[Math.round(time * (shapes.length - 1))];
    const frame = Math.round(time * (part.poses.length - 1));
    const inTheWay = clashes.some((c) => c.frames.includes(frame));
    material.clash.value = inTheWay && distance < 0.01 ? 0.75 : 0;
    invalidate();
  }, [apart, away, clashes, invalidate, material, motion, part, shapes, shift]);

  useLayoutEffect(() => {
    follow();
    const stops = [motion.subscribe(follow), apart.subscribe(follow)];
    return () => stops.forEach((stop) => stop());
  }, [apart, follow, motion]);

  return (
    <group ref={group}>
      <mesh ref={solid} geometry={shapes[0]} material={material} castShadow receiveShadow />
      {planes ? null : <Edges geometry={edges} />}
    </group>
  );
}
