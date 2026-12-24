import { OrbitControls, OrthographicCamera, PerspectiveCamera } from "@react-three/drei";
import { useFrame, useThree } from "@react-three/fiber";
import { type ComponentRef, useLayoutEffect, useRef } from "react";
import * as THREE from "three";
import type { Bed, View } from "@/lib/types";

const FOV = 32;

/** Unit vectors from the target towards the camera. */
const DIRECTIONS: Record<View, [number, number, number]> = {
  iso: [0.55, -0.7, 0.46],
  // A hair off vertical keeps the plate square to the screen.
  top: [0, -1e-4, 1],
  bottom: [0, -1e-4, -1],
  front: [0, -1, 0],
  back: [0, 1, 0],
  right: [1, 0, 0],
  left: [-1, 0, 0],
};

export type Insets = { left: number; right: number; top: number; bottom: number };

type Props = {
  /** Reads what to frame at the moment the camera is placed. */
  frame: () => THREE.Box3;
  bed: Bed;
  view: View | null;
  /** Changes whenever the camera should be placed again, even for the same view. */
  viewKey: number;
  /** Ease to the new place. Off when the user asked for less motion. */
  glide: boolean;
  /** How much of each side is covered by panels, in pixels. */
  insets: Insets;
  onFreeOrbit: () => void;
  /** Called with the camera's orientation whenever it turns. */
  onTurn: (matrix: THREE.Matrix4) => void;
};

export function CameraRig({ frame, bed, view, viewKey, glide, insets, onFreeOrbit, onTurn }: Props) {
  const controls = useRef<ComponentRef<typeof OrbitControls>>(null);
  const perspective = useRef<THREE.PerspectiveCamera>(null);
  const ortho = useRef<THREE.OrthographicCamera>(null);
  const size = useThree((s) => s.size);
  const invalidate = useThree((s) => s.invalidate);
  // Switching cameras replaces the controls, which then need the target again.
  const activeControls = useThree((s) => s.controls);
  const lastFlat = useRef(false);
  if (view) lastFlat.current = view !== "iso";
  const flat = lastFlat.current;
  const placed = useRef(false);
  const ease = useRef<{
    from: THREE.Vector3;
    to: THREE.Vector3;
    fromTarget: THREE.Vector3;
    toTarget: THREE.Vector3;
    fromZoom: number;
    toZoom: number;
    started: number;
  } | null>(null);

  useFrame(({ camera }) => {
    onTurn(camera.matrixWorldInverse);
    const motion = ease.current;
    const orbit = controls.current;
    if (!motion || !orbit) return;
    const t = Math.min(1, (performance.now() - motion.started) / 280);
    const k = 1 - (1 - t) ** 3;
    camera.position.lerpVectors(motion.from, motion.to, k);
    orbit.target.lerpVectors(motion.fromTarget, motion.toTarget, k);
    if (camera instanceof THREE.OrthographicCamera) {
      camera.zoom = motion.fromZoom + (motion.toZoom - motion.fromZoom) * k;
      camera.updateProjectionMatrix();
    }
    orbit.update();
    invalidate();
    if (t >= 1) ease.current = null;
  });

  const { left, right: far, top, bottom } = insets;
  const clear = {
    width: Math.max(size.width - left - far, 100),
    height: Math.max(size.height - top - bottom, 100),
  };

  // Moves the middle of the picture into the part of the window that is not covered.
  useLayoutEffect(() => {
    const { width, height } = size;
    if (width === 0 || height === 0) return;
    for (const camera of [perspective.current, ortho.current]) {
      camera?.setViewOffset(width, height, (far - left) / 2, (bottom - top) / 2, width, height);
    }
    invalidate();
  }, [bottom, far, invalidate, left, size, top]);

  useLayoutEffect(() => {
    const orbit = controls.current;
    if (!orbit || !view || size.width === 0) return;
    const box = frame();
    const target = new THREE.Vector3();
    const extent = new THREE.Vector3(bed.x, bed.y, 0);
    if (!box.isEmpty()) {
      box.getCenter(target);
      box.getSize(extent);
    }
    const direction = new THREE.Vector3(...DIRECTIONS[view]).normalize();
    const camera = view === "iso" ? perspective.current : ortho.current;
    if (!camera) return;
    const from = camera.position.clone();
    const fromTarget = orbit.target.clone();
    const fromZoom = camera instanceof THREE.OrthographicCamera ? camera.zoom : 1;

    // Measure the framed box in screen axes so it fills the pane from any side.
    camera.position.copy(target).addScaledVector(direction, 1);
    camera.lookAt(target);
    const right = new THREE.Vector3().setFromMatrixColumn(camera.matrix, 0);
    const up = new THREE.Vector3().setFromMatrixColumn(camera.matrix, 1);
    const along = (axis: THREE.Vector3) =>
      Math.abs(axis.x) * extent.x + Math.abs(axis.y) * extent.y + Math.abs(axis.z) * extent.z;
    const width = Math.max(along(right), 8);
    const height = Math.max(along(up), 8);
    const margin = box.isEmpty() ? 1.12 : 1.45;

    if (camera instanceof THREE.PerspectiveCamera) {
      const tan = Math.tan(THREE.MathUtils.degToRad(FOV / 2));
      // The field of view spans the whole window, of which only a part is clear.
      const fit =
        Math.max(height / clear.height, width / clear.width) * (size.height / 2) / tan;
      camera.position.copy(target).addScaledVector(direction, fit * margin + along(direction) / 2);
    } else {
      camera.position.copy(target).addScaledVector(direction, 1500);
      camera.zoom = Math.min(clear.width / width, clear.height / height) / margin;
    }
    camera.updateProjectionMatrix();
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (glide && placed.current && !reduce) {
      ease.current = {
        from,
        to: camera.position.clone(),
        fromTarget,
        toTarget: target.clone(),
        fromZoom,
        toZoom: camera instanceof THREE.OrthographicCamera ? camera.zoom : 1,
        started: performance.now(),
      };
      camera.position.copy(from);
      orbit.target.copy(fromTarget);
      if (camera instanceof THREE.OrthographicCamera) {
        camera.zoom = fromZoom;
        camera.updateProjectionMatrix();
      }
    } else {
      ease.current = null;
      orbit.target.copy(target);
      orbit.update();
    }
    placed.current = true;
    invalidate();
  }, [
    activeControls,
    bed,
    flat,
    frame,
    glide,
    invalidate,
    clear.height,
    clear.width,
    size.height,
    size.width,
    view,
    viewKey,
  ]);

  return (
    <>
      <PerspectiveCamera ref={perspective} makeDefault={!flat} fov={FOV} near={1} far={6000} />
      <OrthographicCamera ref={ortho} makeDefault={flat} near={0.1} far={6000} />
      <OrbitControls
        ref={controls}
        makeDefault
        enableDamping={false}
        maxZoom={200}
        minZoom={0.3}
        minDistance={5}
        maxDistance={3000}
        onEnd={() => {
          const orbit = controls.current;
          if (!orbit || !view) return;
          const now = orbit.object.position.clone().sub(orbit.target).normalize();
          const set = new THREE.Vector3(...DIRECTIONS[view]).normalize();
          if (now.dot(set) < 0.9999) onFreeOrbit();
        }}
      />
    </>
  );
}
