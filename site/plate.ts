/** The live plates on the website, drawn the way the app draws them. */
import * as THREE from "three";
import { toCreasedNormals } from "three/examples/jsm/utils/BufferGeometryUtils.js";

type Report = {
  size: { x: number; y: number; z: number };
  volume: number;
  wall: number;
  overhang: number;
  watertight: boolean;
  supports: boolean;
};
type Part = {
  positions: number[];
  indices: number[];
  colors: Array<{ triangles: number; color: string | null }>;
  report: Report;
};
type Catalogue = { parts: Record<string, Part>; hooks: Record<string, Part> };

THREE.Object3D.DEFAULT_UP.set(0, 0, 1);

const BED = 220;
const PLAIN = "#f7f5ef";
const PRINT_MS = 3200;
const FOV = 26;
const REST = { azimuth: Math.atan2(-0.7, 0.55), polar: Math.atan2(Math.hypot(0.55, 0.7), 0.46) };
/** Low enough to look up at what hangs over the plate. */
const BELOW = { azimuth: REST.azimuth - 0.25, polar: 1.86 };
const still = window.matchMedia("(prefers-reduced-motion: reduce)");

function sheetOutline(): THREE.Shape {
  const [h, r, tab, slope] = [BED / 2, 9, 46, 5];
  const front = -h - 15;
  const shape = new THREE.Shape();
  shape.moveTo(-h + r, -h);
  shape.lineTo(-tab - slope, -h);
  shape.lineTo(-tab + slope, front + 2);
  shape.quadraticCurveTo(-tab + slope + 1, front, -tab + slope + 4, front);
  shape.lineTo(tab - slope - 4, front);
  shape.quadraticCurveTo(tab - slope - 1, front, tab - slope, front + 2);
  shape.lineTo(tab + slope, -h);
  shape.lineTo(h - r, -h);
  shape.quadraticCurveTo(h, -h, h, -h + r);
  shape.lineTo(h, h - r);
  shape.quadraticCurveTo(h, h, h - r, h);
  shape.lineTo(-h + r, h);
  shape.quadraticCurveTo(-h, h, -h, h - r);
  shape.lineTo(-h, -h + r);
  shape.quadraticCurveTo(-h, -h, -h + r, -h);
  return shape;
}

function drawn(width: number, height: number, draw: (c: CanvasRenderingContext2D) => void) {
  const canvas = Object.assign(document.createElement("canvas"), { width, height });
  draw(canvas.getContext("2d")!);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.anisotropy = 8;
  return texture;
}

function gridLines(major: boolean): THREE.BufferGeometry {
  const h = BED / 2;
  const points: number[] = [];
  for (let i = -10; i <= 10; i++) {
    if ((i % 5 === 0) === major) points.push(i * 10, -h, 0, i * 10, h, 0, -h, i * 10, 0, h, i * 10, 0);
  }
  return new THREE.BufferGeometry().setAttribute("position", new THREE.Float32BufferAttribute(points, 3));
}

function printSheet(): THREE.Group {
  const sheet = new THREE.Group();
  const outline = sheetOutline();
  const slab = new THREE.Mesh(
    new THREE.ExtrudeGeometry(outline, { depth: 3, bevelEnabled: false, curveSegments: 12 }),
    // Without its caps, so the underside of a part can be seen from below.
    [new THREE.MeshBasicMaterial({ visible: false }), new THREE.MeshBasicMaterial({ color: "#dba21f" })],
  );
  slab.position.z = -3.1;
  const top = new THREE.Mesh(
    new THREE.ShapeGeometry(outline, 12),
    new THREE.MeshStandardMaterial({ color: "#ffd257", roughness: 1 }),
  );
  top.position.z = -0.05;
  top.receiveShadow = true;
  const line = (major: boolean, color: string, opacity: number) =>
    new THREE.LineSegments(gridLines(major), new THREE.LineBasicMaterial({ color, transparent: true, opacity }));
  const shade = new THREE.Mesh(
    new THREE.PlaneGeometry((BED * 256) / 168, (BED * 256) / 168),
    new THREE.MeshBasicMaterial({
      map: drawn(256, 256, (c) => {
        c.shadowColor = "#0b4a3a";
        c.shadowBlur = 44;
        c.shadowOffsetX = 256;
        c.fillRect(44 - 256, 44, 168, 168);
      }),
      transparent: true,
      opacity: 0.42,
      depthWrite: false,
    }),
  );
  shade.position.set(BED * 0.025, -BED * 0.03, -3.6);
  sheet.add(shade, slab, top, line(false, "#c98a00", 0.26), line(true, "#b87a00", 0.5));
  void document.fonts.load("600 88px Rubik").then(() => {
    const label = new THREE.Mesh(
      new THREE.PlaneGeometry(79, 79 / 8),
      new THREE.MeshBasicMaterial({
        map: drawn(1024, 128, (c) => {
          c.font = "600 88px Rubik";
          c.textAlign = "center";
          c.textBaseline = "middle";
          c.fillStyle = "#7a4c00";
          c.fillText(`${BED} × ${BED} mm`, 512, 68);
        }),
        transparent: true,
        depthWrite: false,
      }),
    );
    label.position.set(0, -BED / 2 - 7, 0);
    sheet.add(label);
    sheet.dispatchEvent({ type: "labelled" } as never);
  });
  return sheet;
}

/** The green nozzle from the app's progress picture, with its orange filament. */
function printHead(): THREE.Group {
  const head = new THREE.Group();
  const profile = [[0, 0], [2.4, 0], [3.4, 1.4], [10, 13], [10, 27], [8.6, 29], [0, 29]];
  const body = new THREE.Mesh(
    new THREE.LatheGeometry(profile.map(([x, y]) => new THREE.Vector2(x, y)), 40),
    new THREE.MeshStandardMaterial({ color: "#0b7a5a", roughness: 0.5 }),
  );
  const collar = new THREE.Mesh(
    new THREE.CylinderGeometry(10.4, 10.4, 3.4, 40),
    new THREE.MeshStandardMaterial({ color: "#ffc53d", roughness: 0.5 }),
  );
  collar.position.y = 20;
  const filament = new THREE.Mesh(
    new THREE.CylinderGeometry(1.9, 1.9, 400, 16),
    new THREE.MeshStandardMaterial({ color: "#ff6a35", roughness: 0.6 }),
  );
  filament.position.y = 229;
  for (const mesh of [body, collar]) mesh.castShadow = true;
  head.add(body, collar, filament);
  head.children.forEach((mesh) => mesh.position.applyAxisAngle(new THREE.Vector3(1, 0, 0), Math.PI / 2));
  head.children.forEach((mesh) => (mesh.rotation.x = Math.PI / 2));
  head.visible = false;
  return head;
}

class Plate {
  private renderer: THREE.WebGLRenderer;
  private scene = new THREE.Scene();
  private camera = new THREE.PerspectiveCamera(FOV, 1, 10, 6000);
  private head = printHead();
  private body = new THREE.Group();
  private part: Part | null = null;
  private azimuth = REST.azimuth;
  private polar = REST.polar;
  private distance = 700;
  private queued = false;
  private printing = 0;
  private gliding = 0;
  private layer = new THREE.Plane(new THREE.Vector3(0, 0, -1), 0);
  private cut = new THREE.Plane(new THREE.Vector3(-1, 0, 0), 0);
  private warn = { value: 0 };
  private hatch = { value: 0 };
  private section = false;
  private paint: Array<string | null> = [];
  private host: HTMLElement;
  private room: number;

  constructor(host: HTMLElement, room: number) {
    this.host = host;
    this.room = room;
    this.renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFShadowMap;
    this.renderer.localClippingEnabled = true;
    const sun = new THREE.DirectionalLight("#ffffff", 1.85);
    sun.position.set(-220, -250, 420);
    sun.castShadow = true;
    sun.shadow.mapSize.set(2048, 2048);
    Object.assign(sun.shadow.camera, { left: -190, right: 190, top: 190, bottom: -190, near: 1, far: 1100 });
    sun.shadow.bias = -0.0005;
    sun.shadow.normalBias = 0.4;
    const sheet = printSheet();
    sheet.addEventListener("labelled" as never, () => this.draw());
    this.scene.add(new THREE.HemisphereLight("#ffffff", "#efe8d8", 1.85), sun, sheet, this.body, this.head);
    host.append(this.renderer.domElement);
    new ResizeObserver(() => this.fit()).observe(host);
    this.fit();
    this.turnable();
  }

  /** Puts a part on the plate, layer by layer unless told otherwise. */
  show(part: Part, { print = true, paint = [] as Array<string | null> } = {}) {
    cancelAnimationFrame(this.printing);
    this.part = part;
    this.paint = paint;
    this.build();
    this.head.visible = false;
    const height = part.report.size.z;
    this.layer.constant = height + 1;
    if (print && !still.matches) this.print(height);
    this.draw();
  }

  look({ overhang, section }: { overhang: boolean; section: boolean }) {
    if (overhang !== (this.warn.value === 1)) this.glide(overhang ? BELOW : REST);
    this.warn.value = overhang ? 1 : 0;
    this.hatch.value = section ? 1 : 0;
    this.section = section;
    this.build();
    this.draw();
  }

  private glide(to: typeof REST) {
    cancelAnimationFrame(this.gliding);
    const from = { azimuth: this.azimuth, polar: this.polar };
    const started = performance.now();
    const step = (now: number) => {
      const t = still.matches ? 1 : THREE.MathUtils.clamp((now - started) / 700, 0, 1);
      const eased = 1 - (1 - t) ** 3;
      this.azimuth = THREE.MathUtils.lerp(from.azimuth, to.azimuth, eased);
      this.polar = THREE.MathUtils.lerp(from.polar, to.polar, eased);
      this.render();
      if (t < 1) this.gliding = requestAnimationFrame(step);
    };
    this.gliding = requestAnimationFrame(step);
  }

  private build() {
    if (!this.part) return;
    for (const old of this.body.children as THREE.Mesh[]) {
      old.geometry.dispose();
      (old.material as THREE.Material).dispose();
    }
    this.body.clear();
    const { positions, indices, colors } = this.part;
    const raw = new THREE.BufferGeometry();
    raw.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
    raw.setIndex(indices);
    const solid = toCreasedNormals(raw, THREE.MathUtils.degToRad(30));
    const tint = new Float32Array(indices.length * 3);
    const color = new THREE.Color();
    let at = 0;
    const runs = colors.length ? colors : [{ triangles: indices.length / 3, color: null }];
    runs.forEach((run, i) => {
      color.set(this.paint[i] ?? run.color ?? PLAIN);
      for (const end = at + run.triangles * 9; at < end; at += 3) color.toArray(tint, at);
    });
    solid.setAttribute("color", new THREE.BufferAttribute(tint, 3));
    const planes = this.section ? [this.layer, this.cut] : [this.layer];
    const mesh = new THREE.Mesh(solid, this.plastic(planes));
    mesh.castShadow = mesh.receiveShadow = true;
    this.body.add(mesh);
    const outline = new THREE.LineSegments(
      new THREE.EdgesGeometry(raw, 30),
      new THREE.LineBasicMaterial({ color: "#2b1c05", transparent: true, opacity: 0.38, clippingPlanes: planes }),
    );
    this.body.add(outline);
    raw.dispose();
  }

  /** The app's plastic: fine layer lines, red overhangs, and hatching where it is cut. */
  private plastic(planes: THREE.Plane[]): THREE.Material {
    const material = new THREE.MeshStandardMaterial({
      vertexColors: true,
      roughness: 0.62,
      side: THREE.DoubleSide,
      shadowSide: THREE.DoubleSide,
      polygonOffset: true,
      polygonOffsetFactor: 1,
      polygonOffsetUnits: 1,
      clippingPlanes: planes,
      clipShadows: true,
    });
    material.onBeforeCompile = (shader) => {
      Object.assign(shader.uniforms, { warnOn: this.warn, hatchOn: this.hatch });
      shader.vertexShader = shader.vertexShader
        .replace("#include <common>", "#include <common>\nvarying float vFacing;\nvarying float vHeight;")
        .replace("#include <begin_vertex>", "#include <begin_vertex>\nvFacing = normal.z;\nvHeight = position.z;");
      shader.fragmentShader = shader.fragmentShader
        .replace(
          "#include <common>",
          "#include <common>\nuniform float warnOn;\nuniform float hatchOn;\nvarying float vFacing;\nvarying float vHeight;",
        )
        .replace(
          "#include <color_fragment>",
          `#include <color_fragment>
          float layer = vHeight / 0.8;
          float groove = smoothstep(0.45, 1.0, abs(fract(layer) - 0.5) * 2.0)
            * (1.0 - smoothstep(0.2, 0.55, fwidth(layer)))
            * (1.0 - smoothstep(0.7, 0.98, abs(vFacing)));
          diffuseColor.rgb *= 1.0 - 0.12 * groove;
          float warn = warnOn * step(vFacing, -0.72) * step(0.05, vHeight);
          diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.87, 0.06, 0.03), warn);`,
        )
        .replace(
          "#include <emissivemap_fragment>",
          "#include <emissivemap_fragment>\ntotalEmissiveRadiance += vec3(0.87, 0.06, 0.03) * warn * 0.35;",
        )
        .replace(
          "#include <colorspace_fragment>",
          `if (!gl_FrontFacing) {
            float line = step(0.78, fract((gl_FragCoord.x + gl_FragCoord.y) / 14.0));
            gl_FragColor = vec4(vColor.rgb * mix(0.86, mix(0.86, 0.6, line), hatchOn), 1.0);
          }
          #include <colorspace_fragment>`,
        );
    };
    return material;
  }

  private print(height: number) {
    const started = performance.now();
    const spot = new THREE.Vector3();
    let placed = false;
    const step = (now: number) => {
      const t = Math.min((now - started) / PRINT_MS, 1);
      const z = height * t;
      this.layer.constant = t < 1 ? z : height + 1;
      const goal = this.outlineAt(Math.min(z, height - 0.05), t * Math.PI * 14);
      if (goal) {
        if (placed) spot.lerp(goal, 0.35);
        else spot.copy(goal);
        placed = true;
      }
      const leave = Math.max(0, (now - started - PRINT_MS) / 450);
      this.head.visible = placed && leave < 1;
      this.head.position.set(spot.x, spot.y, z + 0.4 + 260 * leave * leave);
      this.render();
      if (leave < 1) this.printing = requestAnimationFrame(step);
    };
    this.printing = requestAnimationFrame(step);
  }

  /** The point on the part's outline at one height, in one direction from its middle. */
  private outlineAt(z: number, angle: number): THREE.Vector3 | null {
    const { positions: p, indices } = this.part!;
    const [dx, dy] = [Math.cos(angle), Math.sin(angle)];
    let best = -Infinity;
    let found: THREE.Vector3 | null = null;
    for (let t = 0; t < indices.length; t += 3) {
      for (let k = 0; k < 3; k++) {
        const a = indices[t + k] * 3;
        const b = indices[t + ((k + 1) % 3)] * 3;
        if (p[a + 2] > z === p[b + 2] > z) continue;
        const f = (z - p[a + 2]) / (p[b + 2] - p[a + 2]);
        const x = p[a] + (p[b] - p[a]) * f;
        const y = p[a + 1] + (p[b + 1] - p[a + 1]) * f;
        const reach = x * dx + y * dy;
        if (reach > best) {
          best = reach;
          found = new THREE.Vector3(x, y, z);
        }
      }
    }
    return found;
  }

  private fit() {
    const { clientWidth: w, clientHeight: h } = this.host;
    if (!w || !h) return;
    this.renderer.setSize(w, h);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    const reach = [-1, 1].flatMap((x) => [-1, 1].map((y) => new THREE.Vector3(x * 112, y * 112, 0)));
    reach.push(new THREE.Vector3(-46, -125, -3), new THREE.Vector3(46, -125, -3), new THREE.Vector3(0, 30, this.room));
    let [near, far] = [200, 4000];
    for (let i = 0; i < 24; i++) {
      this.distance = (near + far) / 2;
      this.aim(REST.azimuth, REST.polar);
      const fits = reach.every((point) => {
        const { x, y } = point.clone().project(this.camera);
        return Math.abs(x) < 0.94 && y < 0.88 && y > -0.78;
      });
      if (fits) far = this.distance;
      else near = this.distance;
    }
    this.render();
  }

  private aim(azimuth: number, polar: number) {
    const target = new THREE.Vector3(0, 0, this.room * 0.22);
    this.camera.position.setFromSphericalCoords(this.distance, polar, 0);
    this.camera.position.set(
      this.distance * Math.sin(polar) * Math.cos(azimuth),
      this.distance * Math.sin(polar) * Math.sin(azimuth),
      this.distance * Math.cos(polar),
    ).add(target);
    this.camera.lookAt(target);
    this.camera.updateMatrixWorld();
  }

  private turnable() {
    const { host } = this;
    const turn = (dx: number, dy: number) => {
      cancelAnimationFrame(this.gliding);
      this.azimuth -= dx;
      this.polar = THREE.MathUtils.clamp(this.polar - dy, 0.25, 1.95);
      this.draw();
    };
    host.addEventListener("pointerdown", (event) => {
      host.setPointerCapture(event.pointerId);
      host.dataset.held = "";
    });
    host.addEventListener("pointermove", (event) => {
      if (!host.hasPointerCapture(event.pointerId)) return;
      turn(event.movementX * 0.008, event.pointerType === "mouse" ? event.movementY * 0.006 : 0);
    });
    const release = () => delete host.dataset.held;
    host.addEventListener("pointerup", release);
    host.addEventListener("pointercancel", release);
    host.addEventListener("keydown", (event) => {
      const by = { ArrowLeft: [-0.15, 0], ArrowRight: [0.15, 0], ArrowUp: [0, -0.1], ArrowDown: [0, 0.1] }[event.key];
      if (!by) return;
      event.preventDefault();
      turn(by[0], by[1]);
    });
  }

  private draw() {
    if (this.queued) return;
    this.queued = true;
    requestAnimationFrame(() => {
      this.queued = false;
      this.render();
    });
  }

  private render() {
    this.aim(this.azimuth, this.polar);
    this.renderer.render(this.scene, this.camera);
  }
}

const mm = (v: number) => String(Math.round(v * 10) / 10);
const grams = (volume: number) => `${((volume / 1000) * 1.24).toFixed(0)} g`;

function fill(root: ParentNode, report: Report) {
  const facts: Record<string, string> = {
    size: `${mm(report.size.x)} × ${mm(report.size.y)} × ${mm(report.size.z)} mm`,
    weight: grams(report.volume),
    wall: `${mm(report.wall)} mm`,
    overhang: `${Math.round(report.overhang)} mm²`,
    watertight: report.watertight ? "Yes" : "No",
    supports: report.supports ? "Needed" : "Not needed",
  };
  for (const cell of root.querySelectorAll<HTMLElement>("[data-fact]")) {
    const name = cell.dataset.fact!;
    cell.textContent = facts[name];
    if (name === "supports") cell.dataset.state = report.supports ? "warn" : "ok";
    if (name === "watertight") cell.dataset.state = report.watertight ? "ok" : "warn";
  }
}

/** Without WebGL, a picture takes the place of the plate. */
function fallBack(element: Element, error: unknown) {
  (element as HTMLElement).dataset.failed = "";
  console.warn("The live plate could not start.", error);
}

/** Starts a plate the first time it is about to be seen. */
function whenNear(element: Element, start: () => void) {
  const watch = new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    watch.disconnect();
    try {
      start();
    } catch (error) {
      fallBack(element, error);
    }
  }, { rootMargin: "120px" });
  watch.observe(element);
}

function startHero({ parts }: Catalogue) {
  const root = document.querySelector<HTMLElement>("#plate")!;
  const plate = new Plate(root.querySelector<HTMLElement>(".live")!, 70);
  const say = root.querySelector<HTMLElement>("[data-prompt]")!;
  const choose = (input: HTMLInputElement) => {
    say.textContent = input.dataset.say!;
    fill(root, parts[input.value].report);
    plate.show(parts[input.value]);
  };
  const inputs = [...root.querySelectorAll<HTMLInputElement>("input[name=part]")];
  for (const input of inputs) input.addEventListener("change", () => choose(input));
  root.querySelector("[data-again]")!.addEventListener("click", () => choose(inputs.find((i) => i.checked)!));
  root.dataset.ready = "";
  choose(inputs.find((input) => input.checked)!);
}

function startBench({ hooks }: Catalogue) {
  const root = document.querySelector<HTMLElement>("#bench")!;
  const plate = new Plate(root.querySelector<HTMLElement>(".live")!, 134);
  const length = root.querySelector<HTMLInputElement>("#hook")!;
  const written = root.querySelector<HTMLOutputElement>("output")!;
  const overhang = root.querySelector<HTMLInputElement>("#overhangs")!;
  const section = root.querySelector<HTMLInputElement>("#section")!;
  const update = () => {
    const part = hooks[length.value];
    const colour = root.querySelector<HTMLInputElement>("input[name=colour]:checked")!.value;
    written.textContent = `${length.value} mm`;
    fill(root, part.report);
    plate.show(part, { print: false, paint: [colour, null] });
  };
  const look = () => plate.look({ overhang: overhang.checked, section: section.checked });
  length.addEventListener("input", update);
  for (const input of root.querySelectorAll("input[name=colour]")) input.addEventListener("change", update);
  overhang.addEventListener("change", look);
  section.addEventListener("change", look);
  root.dataset.ready = "";
  update();
  look();
}

const [hero, bench] = ["#plate", "#bench"].map((id) => document.querySelector(id)!);
try {
  const catalogue: Catalogue = await (await fetch(new URL(/* @vite-ignore */ "parts.json", import.meta.url))).json();
  whenNear(hero, () => startHero(catalogue));
  whenNear(bench, () => startBench(catalogue));
} catch (error) {
  for (const element of [hero, bench]) fallBack(element, error);
}
