import * as THREE from "three";
import { toCreasedNormals } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { MeshBuffers } from "@/lib/types";

/** Matches the harness: steeper than 45° from vertical, and not resting on the bed. */
const OVERHANG_NZ = -0.72;
const BED_EPS = 0.05;
const CREASE = THREE.MathUtils.degToRad(30);
/** Outlines of denser meshes take long to find and only darken them. */
const MAX_OUTLINED = 150_000;

/** Same as `--plain`, for parts without a colour of their own. */
const PLAIN = "#f7f5ef";
const WARN = new THREE.Color("#f0452d");
const CLASH = new THREE.Color("#dc1f3c");
const LAYER_MM = 0.2;

type Shift = [number, number, number];

export function partGeometry(mesh: MeshBuffers, shift: Shift = [0, 0, 0]): THREE.BufferGeometry {
  const { indices, colors } = mesh;
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(mesh.positions, 3));
  geometry.setIndex(indices);
  geometry.translate(...shift);
  const solid = toCreasedNormals(geometry, CREASE);
  const paint = new Float32Array(indices.length * 3);
  const color = new THREE.Color();
  let at = 0;
  for (const run of colors.length ? colors : [{ triangles: indices.length / 3, color: null }]) {
    color.set(run.color ?? PLAIN);
    for (const end = at + run.triangles * 9; at < end; at += 3) color.toArray(paint, at);
  }
  solid.setAttribute("color", new THREE.BufferAttribute(paint, 3));
  return solid;
}

export function edgesOf(mesh: MeshBuffers, shift: Shift = [0, 0, 0]): THREE.BufferGeometry | null {
  if (mesh.indices.length / 3 > MAX_OUTLINED) return null;
  const solid = new THREE.BufferGeometry();
  solid.setAttribute("position", new THREE.Float32BufferAttribute(mesh.positions, 3));
  solid.setIndex(mesh.indices);
  solid.translate(...shift);
  const edges = new THREE.EdgesGeometry(solid, 30);
  solid.dispose();
  return edges;
}

export type PartMaterial = THREE.MeshStandardMaterial & { clash: { value: number } };

/**
 * Colours overhangs per pixel, so the edge of the warning follows a curve
 * instead of the triangles that make it up. Where a plane cuts the part, the
 * back of its surface is drawn as hatching, which reads as a filled section.
 * Layers show once they are wide enough on screen to be told apart.
 */
export function partMaterial({
  overhang,
  layers,
  planes,
}: {
  overhang: boolean;
  layers: boolean;
  planes: THREE.Plane[] | null;
}): PartMaterial {
  const material = new THREE.MeshStandardMaterial({
    vertexColors: true,
    roughness: 0.62,
    metalness: 0,
    polygonOffset: true,
    polygonOffsetFactor: 1,
    polygonOffsetUnits: 1,
    side: planes ? THREE.DoubleSide : THREE.FrontSide,
    clippingPlanes: planes,
    clipShadows: true,
  });
  const clash = { value: 0 };
  material.onBeforeCompile = (shader) => {
    shader.uniforms.warnColor = { value: WARN };
    shader.uniforms.clashColor = { value: CLASH };
    shader.uniforms.clash = clash;
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", "#include <common>\nvarying float vFacing;\nvarying float vHeight;")
      .replace(
        "#include <begin_vertex>",
        "#include <begin_vertex>\nvFacing = normal.z;\nvHeight = position.z;",
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        uniform vec3 warnColor;
        uniform vec3 clashColor;
        uniform float clash;
        varying float vFacing;
        varying float vHeight;`,
      )
      .replace(
        "#include <color_fragment>",
        `#include <color_fragment>
        float layer = vHeight / ${LAYER_MM};
        float groove = smoothstep(0.45, 1.0, abs(fract(layer) - 0.5) * 2.0)
          * (1.0 - smoothstep(0.2, 0.55, fwidth(layer)))
          * (1.0 - smoothstep(0.7, 0.98, abs(vFacing)));
        diffuseColor.rgb *= 1.0 - ${layers ? "0.16" : "0.0"} * groove;
        float soft = max(fwidth(vFacing), 1e-4);
        float warn = ${overhang ? "1.0" : "0.0"}
          * (1.0 - smoothstep(${OVERHANG_NZ} - soft, ${OVERHANG_NZ} + soft, vFacing))
          * step(${BED_EPS}, vHeight);
        diffuseColor.rgb = mix(diffuseColor.rgb, warnColor, warn);
        diffuseColor.rgb = mix(diffuseColor.rgb, clashColor, clash);`,
      )
      // Overhangs face away from the light, so they need some of their own.
      .replace(
        "#include <emissivemap_fragment>",
        "#include <emissivemap_fragment>\ntotalEmissiveRadiance += warnColor * warn * 0.35;",
      );
    if (planes) {
      shader.fragmentShader = shader.fragmentShader.replace(
        "#include <opaque_fragment>",
        `#include <opaque_fragment>
        if (!gl_FrontFacing) {
          float line = step(0.78, fract((gl_FragCoord.x + gl_FragCoord.y) / 11.0));
          gl_FragColor = vec4(vColor.rgb * mix(0.85, 0.62, line), 1.0);
        }`,
      );
    }
  };
  material.customProgramCacheKey = () => `part-${overhang}-${layers}-${planes !== null}`;
  return Object.assign(material, { clash });
}
