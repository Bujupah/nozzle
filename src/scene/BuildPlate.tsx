import { Canvas, useThree } from "@react-three/fiber";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import * as THREE from "three";
import type { Clock } from "@/lib/clock";
import type { Axis, Bed, Mark, MarkKind, MeshBuffers, Version, View } from "@/lib/types";
import { Point } from "@/scene/Point";
import { CameraRig, type Insets } from "@/scene/CameraRig";
import { arrange, assemblyBox, draftBox, layoutOf, printBox } from "@/scene/layout";
import { Measure } from "@/scene/Measure";
import { AssembledParts, DraftPart, PrintPart } from "@/scene/Parts";
import { BuildVolume, Plate } from "@/scene/Plate";

THREE.Object3D.DEFAULT_UP.set(0, 0, 1);

type Props = {
  bed: Bed;
  versions: Version[];
  /** The part as far as it has been written, shown instead of the versions. */
  draft: { mesh: MeshBuffers; assembled: boolean } | null;
  /** Show the parts of the first version put together. */
  assembled: boolean;
  /** Ease the camera to a new framing instead of jumping. */
  glide: boolean;
  hidden: ReadonlySet<number>;
  motion: Clock;
  apart: Clock;
  /** Cuts the part open across one axis. */
  section: { axis: Axis; at: Clock } | null;
  measuring: boolean;
  pointing: boolean;
  markKind: MarkKind;
  onMark: (mark: Mark) => void;
  overhang: boolean;
  view: View | null;
  viewKey: number;
  /** How much of each side is covered by panels, in pixels. */
  insets: Insets;
  onFreeOrbit: () => void;
  onTurn: (matrix: THREE.Matrix4) => void;
};

export function BuildPlate(props: Props) {
  const {
    bed,
    versions,
    draft,
    assembled,
    hidden,
    motion,
    apart,
    section,
    measuring,
    pointing,
    markKind,
    onMark,
    overhang,
  } = props;
  const pickMesh = versions[0]?.mesh ?? null;
  const pickShift = useMemo((): [number, number, number] => {
    const bounds = versions[0]?.report.bounds;
    if (!bounds) return [0, 0, 0];
    const { min, max } = bounds;
    return [-(min.x + max.x) / 2, -(min.y + max.y) / 2, -min.z];
  }, [versions]);
  const placed = useMemo(() => arrange(versions), [versions]);
  const assembly = (!draft && assembled && versions[0]?.assembly) || null;
  const layout = useMemo(() => (assembly ? layoutOf(assembly) : null), [assembly]);

  const frame = useCallback(() => {
    if (draft) return draftBox(draft.mesh, draft.assembled);
    return assembly && layout
      ? assemblyBox(assembly, layout, apart.get())
      : printBox(versions);
  }, [apart, assembly, draft, layout, versions]);

  const tooBig =
    !assembly &&
    placed.some(({ version }) => {
      const { size } = version.report.bounds;
      return size.x > bed.x || size.y > bed.y || size.z > bed.z;
    });
  const axis = section?.axis ?? null;
  const planes = useMemo(() => (axis ? [cuttingPlane(axis)] : null), [axis]);

  return (
    <Canvas
      flat
      shadows="percentage"
      frameloop="demand"
      gl={{ antialias: true, localClippingEnabled: true, preserveDrawingBuffer: true }}
      dpr={[1, 2]}
    >
      <hemisphereLight args={["#ffffff", "#efe8d8", 1.85]} />
      <Sun frame={frame} />
      <Plate bed={bed} />
      {tooBig ? <BuildVolume bed={bed} /> : null}
      <Measure
        key={`${measuring}-${assembled}-${versions.map((v) => v.attempt).join()}`}
        active={measuring && !pointing}
        planes={planes}
      >
        <Point
          active={pointing && !draft}
          kind={markKind}
          mesh={pickMesh}
          shift={pickShift}
          part={null}
          onMark={onMark}
        >
        {draft ? (
          <DraftPart
            mesh={draft.mesh}
            assembled={draft.assembled}
            overhang={overhang}
            planes={planes}
          />
        ) : assembly && layout ? (
          <AssembledParts
            assembly={assembly}
            layout={layout}
            hidden={hidden}
            motion={motion}
            apart={apart}
            planes={planes}
          />
        ) : (
          placed.map(({ version, x }) => (
            <PrintPart
              key={version.attempt}
              version={version}
              x={x}
              overhang={overhang}
              planes={planes}
              labelled={placed.length > 1}
            />
          ))
        )}
        </Point>
      </Measure>
      {section && planes ? <Cut {...section} apart={apart} plane={planes[0]} frame={frame} /> : null}
      <CameraRig
        frame={frame}
        bed={bed}
        view={props.view}
        viewKey={props.viewKey}
        glide={props.glide}
        insets={props.insets}
        onFreeOrbit={props.onFreeOrbit}
        onTurn={props.onTurn}
      />
    </Canvas>
  );
}

/** Removes the side that faces the usual view, so the inside can be seen. */
function cuttingPlane(axis: Axis): THREE.Plane {
  const normals = { x: [-1, 0, 0], y: [0, 1, 0], z: [0, 0, -1] } as const;
  return new THREE.Plane(new THREE.Vector3(...normals[axis]), 0);
}

function Cut({
  axis,
  at,
  apart,
  plane,
  frame,
}: {
  axis: Axis;
  at: Clock;
  apart: Clock;
  plane: THREE.Plane;
  frame: () => THREE.Box3;
}) {
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => {
    let box = frame();
    const follow = () => {
      // A little past both ends, so that the whole part shows at 100%.
      const place = THREE.MathUtils.lerp(box.min[axis] - 0.01, box.max[axis] + 0.01, at.get());
      plane.constant = plane.normal[axis] < 0 ? place : -place;
      invalidate();
    };
    follow();
    const stops = [
      at.subscribe(follow),
      apart.subscribe(() => {
        box = frame();
        follow();
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, [apart, at, axis, frame, invalidate, plane]);
  return null;
}

function Sun({ frame }: { frame: () => THREE.Box3 }) {
  const light = useRef<THREE.DirectionalLight>(null);
  const size = useMemo(() => {
    const box = frame();
    return box.isEmpty() ? 60 : box.getSize(new THREE.Vector3()).length();
  }, [frame]);
  useLayoutEffect(() => {
    const camera = light.current?.shadow.camera;
    if (!camera) return;
    camera.left = camera.bottom = -size;
    camera.right = camera.top = size;
    camera.near = 1;
    camera.far = size * 6;
    camera.updateProjectionMatrix();
  }, [size]);
  return (
    <directionalLight
      ref={light}
      castShadow
      intensity={1.85}
      position={[-size * 1.1, -size * 1.25, size * 2.1]}
      shadow-mapSize={[2048, 2048]}
      shadow-bias={-0.0005}
      shadow-normalBias={size * 0.002}
    />
  );
}
