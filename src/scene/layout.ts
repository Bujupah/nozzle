import * as THREE from "three";
import type { Assembly, AssemblyPart, Bounds, MeshBuffers, Version } from "@/lib/types";

/** How far parts move apart, as a share of the distance between them. */
const SPREAD = 1.1;
/** Space between versions shown side by side. */
const GAP = 12;

export type Layout = {
  /** Moves the assembly to the middle of the plate. */
  shift: THREE.Vector3;
  /** Where each part goes when the assembly is pulled apart completely. */
  apart: THREE.Vector3[];
};

/** Whether the motion ends where it began, like a wheel and unlike a lid. */
export function isCycle({ parts, frames }: Assembly): boolean {
  return parts.every(({ poses, shapes }) => {
    const [first, last] = [poses[0], poses[frames - 1]];
    return shapes.length === 0 && first.every((v, i) => Math.abs(v - last[i]) < 1e-4);
  });
}

function boxAt(part: AssemblyPart, frame: number): THREE.Box3 {
  const { positions } = part.shapes[frame] ?? part.mesh;
  const pose = new THREE.Matrix4().fromArray(part.poses[frame]);
  const box = new THREE.Box3();
  const point = new THREE.Vector3();
  // Every corner of a dense mesh is not needed to frame it.
  const step = Math.max(1, Math.floor(positions.length / 3 / 2000)) * 3;
  for (let i = 0; i < positions.length; i += step) {
    box.expandByPoint(point.fromArray(positions, i).applyMatrix4(pose));
  }
  return box;
}

export function layoutOf(assembly: Assembly): Layout {
  const boxes = assembly.parts.map((part) => boxAt(part, 0));
  const all = boxes.reduce((sum, box) => sum.union(box), new THREE.Box3());
  const middle = all.getCenter(new THREE.Vector3());
  const height = all.max.z - all.min.z;
  const centers = boxes.map((box) => box.getCenter(new THREE.Vector3()));
  const byHeight = centers.map((_, i) => i).sort((a, b) => centers[a].z - centers[b].z);
  const lowest = Math.min(...centers.map((c) => c.z));
  return {
    shift: new THREE.Vector3(-middle.x, -middle.y, 0),
    apart: centers.map((c, i) => {
      // Parts inside each other share a centre, so their order moves them too.
      const lift = (c.z - lowest) * SPREAD + byHeight.indexOf(i) * height * 0.15;
      return new THREE.Vector3((c.x - middle.x) * SPREAD, (c.y - middle.y) * SPREAD, lift);
    }),
  };
}

/** Lines versions up along X, centred on the plate. */
export function arrange(versions: Version[]): Array<{ version: Version; x: number }> {
  const widths = versions.map((v) => v.report.bounds.size.x);
  const total = widths.reduce((sum, w) => sum + w, 0) + GAP * Math.max(versions.length - 1, 0);
  let edge = -total / 2;
  return versions.map((version, i) => {
    const x = edge + widths[i] / 2;
    edge += widths[i] + GAP;
    return { version, x };
  });
}

/** The box around a mesh, in the coordinates it was built in. */
export function meshBounds(mesh: MeshBuffers): Bounds {
  const min = { x: Infinity, y: Infinity, z: Infinity };
  const max = { x: -Infinity, y: -Infinity, z: -Infinity };
  for (let i = 0; i < mesh.positions.length; i += 3) {
    min.x = Math.min(min.x, mesh.positions[i]);
    min.y = Math.min(min.y, mesh.positions[i + 1]);
    min.z = Math.min(min.z, mesh.positions[i + 2]);
    max.x = Math.max(max.x, mesh.positions[i]);
    max.y = Math.max(max.y, mesh.positions[i + 1]);
    max.z = Math.max(max.z, mesh.positions[i + 2]);
  }
  return {
    min,
    max,
    size: { x: max.x - min.x, y: max.y - min.y, z: max.z - min.z },
  };
}

/** Space a part that is still being written takes up, centred on the plate. */
export function draftBox(mesh: MeshBuffers, assembled: boolean): THREE.Box3 {
  const { size, min } = meshBounds(mesh);
  const z = assembled ? min.z : 0;
  return new THREE.Box3(
    new THREE.Vector3(-size.x / 2, -size.y / 2, z),
    new THREE.Vector3(size.x / 2, size.y / 2, z + size.z),
  );
}

/** Space the versions take up on the plate. */
export function printBox(versions: Version[]): THREE.Box3 {
  const box = new THREE.Box3();
  for (const { version, x } of arrange(versions)) {
    const { size } = version.report.bounds;
    box.expandByPoint(new THREE.Vector3(x - size.x / 2, -size.y / 2, 0));
    box.expandByPoint(new THREE.Vector3(x + size.x / 2, size.y / 2, size.z));
  }
  return box;
}

/** Space the parts take up during the whole motion. */
export function assemblyBox(assembly: Assembly, layout: Layout, apart: number): THREE.Box3 {
  const box = new THREE.Box3();
  assembly.parts.forEach((part, i) => {
    const move = layout.shift.clone().addScaledVector(layout.apart[i], apart);
    for (let frame = 0; frame < assembly.frames; frame += 4) {
      box.union(boxAt(part, frame).translate(move));
    }
  });
  return box;
}

const from = { at: new THREE.Vector3(), turn: new THREE.Quaternion(), size: new THREE.Vector3() };
const to = { at: new THREE.Vector3(), turn: new THREE.Quaternion(), size: new THREE.Vector3() };
const matrix = new THREE.Matrix4();

/** Puts an object where the part is at one moment, between two frames if need be. */
export function pose(object: THREE.Object3D, part: AssemblyPart, time: number, move: THREE.Vector3) {
  const at = time * (part.poses.length - 1);
  const frame = Math.min(Math.floor(at), part.poses.length - 1);
  const next = Math.min(frame + 1, part.poses.length - 1);
  matrix.fromArray(part.poses[frame]).decompose(from.at, from.turn, from.size);
  matrix.fromArray(part.poses[next]).decompose(to.at, to.turn, to.size);
  object.position.lerpVectors(from.at, to.at, at - frame).add(move);
  object.quaternion.slerpQuaternions(from.turn, to.turn, at - frame);
}
