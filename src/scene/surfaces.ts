import type { MeshBuffers } from "@/lib/types";

export type Surface = {
  triangles: number[];
  normal: [number, number, number];
  centre: [number, number, number];
  size: [number, number, number];
};

const cache = new WeakMap<MeshBuffers, Surface[]>();

/** Groups triangles that share a plane, so a click can name a whole face. */
export function surfacesOf(mesh: MeshBuffers): Surface[] {
  const known = cache.get(mesh);
  if (known) return known;
  const parent = mesh.indices.length / 3;
  const groups = new Map<string, number[]>();
  for (let t = 0; t < parent; t++) {
    const key = planeKey(mesh, t);
    const list = groups.get(key);
    if (list) list.push(t);
    else groups.set(key, [t]);
  }
  const surfaces = [...groups.values()].map((triangles) => describe(mesh, triangles));
  cache.set(mesh, surfaces);
  return surfaces;
}

export function surfaceAt(mesh: MeshBuffers, triangle: number): Surface | null {
  return surfacesOf(mesh).find((surface) => surface.triangles.includes(triangle)) ?? null;
}

function planeKey(mesh: MeshBuffers, triangle: number): string {
  const [a, b, c] = corners(mesh, triangle);
  const n = normal(a, b, c);
  const d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
  const round = (v: number) => Math.round(v * 50) / 50;
  return `${round(n[0])},${round(n[1])},${round(n[2])},${round(d)}`;
}

function describe(mesh: MeshBuffers, triangles: number[]): Surface {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  const sum = [0, 0, 0];
  let count = 0;
  for (const t of triangles) {
    for (const p of corners(mesh, t)) {
      for (let i = 0; i < 3; i++) {
        min[i] = Math.min(min[i], p[i]);
        max[i] = Math.max(max[i], p[i]);
        sum[i] += p[i];
      }
      count++;
    }
  }
  const [a, b, c] = corners(mesh, triangles[0]);
  return {
    triangles,
    normal: normal(a, b, c),
    centre: [sum[0] / count, sum[1] / count, sum[2] / count],
    size: [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
  };
}

function corners(mesh: MeshBuffers, triangle: number): Array<[number, number, number]> {
  return [0, 1, 2].map((k) => {
    const i = mesh.indices[triangle * 3 + k] * 3;
    return [mesh.positions[i], mesh.positions[i + 1], mesh.positions[i + 2]];
  });
}

function normal(
  a: [number, number, number],
  b: [number, number, number],
  c: [number, number, number],
): [number, number, number] {
  const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  const v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
  const n: [number, number, number] = [
    u[1] * v[2] - u[2] * v[1],
    u[2] * v[0] - u[0] * v[2],
    u[0] * v[1] - u[1] * v[0],
  ];
  const len = Math.hypot(...n) || 1;
  return [n[0] / len, n[1] / len, n[2] / len];
}
