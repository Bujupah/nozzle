/**
 * Makes the website's live plate: `website/plate.js` and `website/parts.json`.
 *
 *   cargo build -p nozzle-harness && node site/build.ts
 *
 * Every part and every number on the page comes from Nozzle's own builder.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { build } from "vite";

const root = path.resolve(import.meta.dirname, "..");
const harness = process.env.NOZZLE_HARNESS ?? path.join(root, "target/debug/nozzle-harness");
const scratch = mkdtempSync(path.join(tmpdir(), "nozzle-site-"));

type Run = { triangles: number; color: string | null };

function make(request: Record<string, unknown>) {
  const run = spawnSync(harness, ["--request"], {
    encoding: "utf8",
    maxBuffer: 1 << 28,
    input: JSON.stringify({
      prompt: "",
      bed: { x: 220, y: 220, z: 250 },
      out_dir: path.join(scratch, "out"),
      data_dir: path.join(scratch, "data"),
      first_attempt: 1,
      max_attempts: 1,
      ...request,
    }),
  });
  if (run.error) throw run.error;
  const events = run.stdout.trim().split("\n").map((line) => JSON.parse(line));
  const ready = events.find((event) => event.type === "version_ready");
  if (!ready) throw new Error(events.at(-1)?.message ?? run.stderr);
  const { mesh, report, critique } = ready.version;
  const round = (v: number) => Math.round(v * 100) / 100;
  const { min, max } = report.bounds;
  const middle = [(min.x + max.x) / 2, (min.y + max.y) / 2, min.z];
  return {
    positions: mesh.positions.map((v: number, i: number) => round(v - middle[i % 3])),
    indices: mesh.indices as number[],
    colors: mesh.colors as Run[],
    report: {
      size: report.bounds.size,
      volume: report.volume_mm3,
      wall: report.min_wall_mm,
      overhang: report.overhang_area_mm2,
      watertight: report.manifold,
      supports: critique.issues.some((issue: { code: string }) => issue.code.startsWith("overhang")),
    },
  };
}

/** Rebuilds a source with one of its sizes set, the way the Sizes panel does. */
function fromSource(name: string, size: string, value: number) {
  const base_source = readFileSync(path.join(root, "site/parts", `${name}.scad`), "utf8");
  return make({ base_source, params: { [size]: value } });
}

const parts = {
  planter: fromSource("planter", "flutes", 18),
  gears: fromSource("gears", "m", 3),
  "hinged-box": fromSource("hinged-box", "w", 70),
  sign: fromSource("sign", "letters", 30),
  "phone-stand": make({ prompt: "Phone stand 80mm wide" }),
  "lidded-box": make({ prompt: "60x40x30 open box with 2mm walls and a lid" }),
  bracket: make({ prompt: "L bracket 50x30x40 with 4 M4 holes" }),
  plate: make({ prompt: "80x50x4 plate with four M4 holes" }),
};
const hooks = Object.fromEntries(
  [42, 50, 58, 66, 74, 82, 90].map((hook) => [hook, fromSource("headphone-stand", "hook", hook)]),
);
rmSync(scratch, { recursive: true });

for (const [name, { indices, report }] of Object.entries({ ...parts, ...hooks })) {
  console.log(name, indices.length / 3, "triangles", JSON.stringify(report));
}
writeFileSync(path.join(root, "website/parts.json"), JSON.stringify({ parts, hooks }));

await build({
  configFile: false,
  root: path.join(root, "site"),
  logLevel: "warn",
  build: {
    outDir: path.join(root, "website"),
    emptyOutDir: false,
    copyPublicDir: false,
    minify: true,
    lib: { entry: "plate.ts", formats: ["es"], fileName: () => "plate.js" },
  },
});
