import { useThree } from "@react-three/fiber";
import { useEffect, useMemo, useState } from "react";
import * as THREE from "three";
import type { Bed } from "@/lib/types";

const SHEET = "#ffd257";
const EDGE = "#dba21f";
const THICKNESS = 3;
const CORNER = 9;
/** The handle at the front of a flexible print sheet. */
const TAB = { width: 92, depth: 15 };
const FONT = "600 88px 'Rubik Variable'";

export function Plate({ bed }: { bed: Bed }) {
  const { minor, major } = useMemo(() => gridLines(bed), [bed]);
  const outline = useMemo(() => sheetOutline(bed), [bed]);
  const slab = useMemo(
    () => new THREE.ExtrudeGeometry(outline, { depth: THICKNESS, bevelEnabled: false, curveSegments: 12 }),
    [outline],
  );
  const top = useMemo(() => new THREE.ShapeGeometry(outline, 12), [outline]);
  const grain = useMemo(grainTexture, []);
  useEffect(
    () => () => {
      for (const thing of [minor, major, slab, top]) thing.dispose();
    },
    [minor, major, slab, top],
  );
  return (
    <group>
      <FloorShadow bed={bed} />
      <mesh geometry={slab} position={[0, 0, -THICKNESS - 0.05]}>
        {/* Without its caps, so the underside of a part stays visible from below. */}
        <meshBasicMaterial attach="material-0" visible={false} />
        <meshBasicMaterial attach="material-1" color={EDGE} />
      </mesh>
      <mesh geometry={top} receiveShadow position={[0, 0, -0.05]}>
        <meshStandardMaterial map={grain} color={SHEET} roughness={1} />
      </mesh>
      <lineSegments geometry={minor}>
        <lineBasicMaterial color="#c98a00" transparent opacity={0.26} />
      </lineSegments>
      <lineSegments geometry={major}>
        <lineBasicMaterial color="#b87a00" transparent opacity={0.5} />
      </lineSegments>
      <TabLabel bed={bed} />
    </group>
  );
}

function sheetOutline({ x, y }: Bed): THREE.Shape {
  const [hx, hy] = [x / 2, y / 2];
  const r = Math.min(CORNER, hx / 3, hy / 3);
  const tab = Math.min(TAB.width / 2, hx * 0.6);
  const slope = 5;
  const front = -hy - TAB.depth;
  const shape = new THREE.Shape();
  shape.moveTo(-hx + r, -hy);
  shape.lineTo(-tab - slope, -hy);
  shape.lineTo(-tab + slope, front + 2);
  shape.quadraticCurveTo(-tab + slope + 1, front, -tab + slope + 4, front);
  shape.lineTo(tab - slope - 4, front);
  shape.quadraticCurveTo(tab - slope - 1, front, tab - slope, front + 2);
  shape.lineTo(tab + slope, -hy);
  shape.lineTo(hx - r, -hy);
  shape.quadraticCurveTo(hx, -hy, hx, -hy + r);
  shape.lineTo(hx, hy - r);
  shape.quadraticCurveTo(hx, hy, hx - r, hy);
  shape.lineTo(-hx + r, hy);
  shape.quadraticCurveTo(-hx, hy, -hx, hy - r);
  shape.lineTo(-hx, -hy + r);
  shape.quadraticCurveTo(-hx, -hy, -hx + r, -hy);
  return shape;
}

/** The powder coating of a textured sheet, repeated every 60 mm. */
function grainTexture(): THREE.Texture {
  const size = 256;
  const data = new Uint8Array(size * size * 4);
  for (let i = 0; i < data.length; i += 4) {
    const light = 242 + Math.random() * 13;
    data.set([light, light, light, 255], i);
  }
  const texture = new THREE.DataTexture(data, size, size);
  texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
  texture.repeat.set(1 / 60, 1 / 60);
  texture.magFilter = THREE.LinearFilter;
  texture.minFilter = THREE.LinearMipmapLinearFilter;
  texture.generateMipmaps = true;
  texture.needsUpdate = true;
  return texture;
}

function canvasTexture(
  width: number,
  height: number,
  draw: (context: CanvasRenderingContext2D) => void,
): THREE.CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (context) draw(context);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.anisotropy = 8;
  return texture;
}

function TabLabel({ bed }: { bed: Bed }) {
  const invalidate = useThree((s) => s.invalidate);
  const [texture, setTexture] = useState<THREE.Texture | null>(null);
  useEffect(() => {
    let made: THREE.Texture | null = null;
    let gone = false;
    void document.fonts.load(FONT).then(() => {
      if (gone) return;
      made = canvasTexture(1024, 128, (context) => {
        context.font = FONT;
        context.textAlign = "center";
        context.textBaseline = "middle";
        context.fillStyle = "#7a4c00";
        context.fillText(`${bed.x} × ${bed.y} mm`, 512, 68);
      });
      setTexture(made);
      invalidate();
    });
    return () => {
      gone = true;
      made?.dispose();
    };
  }, [bed.x, bed.y, invalidate]);
  if (!texture) return null;
  const width = Math.min(TAB.width, bed.x * 0.6) * 0.86;
  return (
    <mesh position={[0, -bed.y / 2 - TAB.depth / 2 + 0.5, 0]}>
      <planeGeometry args={[width, width / 8]} />
      <meshBasicMaterial map={texture} transparent depthWrite={false} />
    </mesh>
  );
}

function FloorShadow({ bed }: { bed: Bed }) {
  const texture = useMemo(
    () =>
      canvasTexture(256, 256, (context) => {
        // WebKit has no canvas filters, so this is the shadow of a square outside the picture.
        context.shadowColor = "#0b4a3a";
        context.shadowBlur = 44;
        context.shadowOffsetX = 256;
        context.fillRect(44 - 256, 44, 168, 168);
      }),
    [],
  );
  useEffect(() => () => texture.dispose(), [texture]);
  const scale = 256 / 168;
  return (
    <mesh position={[bed.x * 0.025, -bed.y * 0.03, -THICKNESS - 0.6]}>
      <planeGeometry args={[bed.x * scale, bed.y * scale]} />
      <meshBasicMaterial map={texture} transparent opacity={0.42} depthWrite={false} />
    </mesh>
  );
}

export function BuildVolume({ bed }: { bed: Bed }) {
  const geometry = useMemo(
    () => new THREE.EdgesGeometry(new THREE.BoxGeometry(bed.x, bed.y, bed.z)),
    [bed],
  );
  return (
    <lineSegments geometry={geometry} position={[0, 0, bed.z / 2]}>
      <lineBasicMaterial color="#c62a1e" transparent opacity={0.7} />
    </lineSegments>
  );
}

function lines(points: number[]): THREE.BufferGeometry {
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(points, 3));
  return geometry;
}

function gridLines({ x, y }: Bed) {
  const [hx, hy] = [x / 2, y / 2];
  const minor: number[] = [];
  const major: number[] = [];
  const add = (half: number, line: (at: number) => number[]) => {
    for (let i = -Math.floor((half - 0.01) / 10); i * 10 < half; i++) {
      (i % 5 === 0 ? major : minor).push(...line(i * 10));
    }
  };
  add(hx, (at) => [at, -hy, 0, at, hy, 0]);
  add(hy, (at) => [-hx, at, 0, hx, at, 0]);
  return { minor: lines(minor), major: lines(major) };
}
