export type Bed = { x: number; y: number; z: number };

export type Vec3 = { x: number; y: number; z: number };

export type Bounds = { min: Vec3; max: Vec3; size: Vec3 };

export type MeshReport = {
  triangles: number;
  vertices: number;
  bounds: Bounds;
  volume_mm3: number;
  manifold: boolean;
  open_edges: number;
  min_wall_mm: number;
  side_wall_mm: number;
  floor_mm: number;
  overhang_area_mm2: number;
  bed_contact_mm2: number;
  fits_bed: boolean;
  tips_at_deg: number;
};

export type Issue = {
  code: string;
  severity: "error" | "warning";
  message: string;
  fix: string | null;
};

export type Critique = { printable: boolean; issues: Issue[]; passed: string[] };

export type Param = {
  key: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  unit: string;
};

export type ColorParam = { key: string; label: string; value: string };

/** The harness owns this shape; the UI only passes it back unchanged. */
export type Spec = {
  shape: string;
  assumptions: string[];
  ignored: string[];
  [key: string]: unknown;
};

export type MeshBuffers = {
  positions: number[];
  indices: number[];
  /** Colours of consecutive triangles. Empty when the part has none. */
  colors: Array<{ triangles: number; color: string | null }>;
};

export type AssemblyPart = {
  name: string;
  mesh: MeshBuffers;
  /** Column-major matrix for every frame. */
  poses: number[][];
  /** The mesh in every frame, when the part changes shape and not just place. */
  shapes: MeshBuffers[];
};

export type Clash = {
  /** Positions in `Assembly.parts`. */
  parts: [number, number];
  volume_mm3: number;
  /** Frames in which they overlap, and the one where they overlap most. */
  frames: number[];
  worst: number;
};

export type Assembly = { parts: AssemblyPart[]; frames: number; clashes: Clash[] };

export type Version = {
  attempt: number;
  reason: string;
  summary: string;
  /** Missing when an agent wrote the part. */
  spec: Spec | null;
  params: Param[];
  colors: ColorParam[];
  changes: string[];
  source: string;
  report: MeshReport;
  critique: Critique;
  thumbnail: string;
  mesh: MeshBuffers;
  /** How the parts go together, when the source describes it. */
  assembly: Assembly | null;
};

export type AgentInfo = { id: string; name: string; state: "ready" | "needs_adapter" };

export type AgentModels = {
  current: string | null;
  available: Array<{ id: string; name: string }>;
};

export type AgentChoice = { id: string; model: string | null };

export type Protocol = "openai" | "anthropic";

export type Preset = {
  id: string;
  name: string;
  protocol: Protocol;
  base: string;
  needs_key: boolean;
};

export type ConnectionInfo = {
  id: string;
  name: string;
  preset: string;
  protocol: Protocol;
  base: string;
  needs_key: boolean;
  has_key: boolean;
};

export type ConnectionDraft = {
  id: string | null;
  name: string;
  preset: string;
  protocol: Protocol;
  base: string;
  needs_key: boolean;
  key: string | null;
};

export type AcpClient = {
  id: string;
  name: string;
  command: string;
};

export type AcpClientDraft = {
  name: string;
  command: string;
};

export type CheckedClient = AcpClient & { models: AgentModels };

export type Activity = "connecting" | "writing" | "correcting" | "reviewing";

/** An image encoded as base64. */
export type Picture = { mime: string; data: string };

export type MarkKind = "surface" | "part" | "area";

/** A place on the part that the user pointed at. */
export type Mark = {
  kind: MarkKind;
  label: string;
  part: string | null;
  centre: [number, number, number];
  normal: [number, number, number] | null;
  size: [number, number, number];
  picture: Picture | null;
};

export type Exchange = { user: string; reply: string };

export type HarnessEvent =
  | { type: "attempt_started"; attempt: number; reason: string }
  | { type: "agent_activity"; attempt: number; agent: string; activity: Activity }
  | { type: "agent_text"; attempt: number; thought: boolean; text: string }
  | {
      type: "part_grew";
      attempt: number;
      mesh: MeshBuffers;
      /** The parts are shown put together, not laid out for printing. */
      assembled: boolean;
      /** Parts and features finished so far that the part did not have before. */
      added: string[];
    }
  | { type: "agent_message"; attempt: number; message: string }
  | { type: "tool_refused"; attempt: number; tool: string }
  | {
      type: "spec_parsed";
      attempt: number;
      summary: string;
      spec: Spec | null;
      params: Param[];
      changes: string[];
    }
  | { type: "code_generated"; attempt: number; language: string; source: string }
  | { type: "compile_ok"; attempt: number; triangles: number; millis: number }
  | { type: "compile_err"; attempt: number; message: string }
  | {
      type: "assembly_checked";
      attempt: number;
      parts: string[];
      moves: boolean;
      clashes: string[];
    }
  | { type: "mesh_report"; attempt: number; report: MeshReport }
  | { type: "vision_critique"; attempt: number; critique: Critique }
  | { type: "artifact_ready"; attempt: number; kind: string; path: string; bytes: number }
  | { type: "version_ready"; version: Version }
  | { type: "needs_input"; message: string; suggestions: string[] }
  | { type: "job_finished"; attempts: number; ok: boolean; stopped: boolean; message: string };

/** Events kept in the conversation. Meshes live in the version list instead. */
export type StepEvent = Exclude<HarnessEvent, { type: "version_ready" }>;

export type JobRequest = {
  prompt: string;
  bed: Bed;
  agent: AgentChoice | null;
  base: Spec | null;
  base_source: string | null;
  history: Exchange[];
  params: Record<string, number>;
  colors: Record<string, string>;
  pictures: Picture[];
  models: string[];
  marks: Mark[];
  open: string | null;
  fix: boolean;
  first_attempt: number;
  max_attempts: number;
};

export type Turn = {
  id: string;
  text: string;
  /** Typed messages show as a bubble; panel edits show as a quiet line. */
  origin: "message" | "panel";
  status: "running" | "done" | "question" | "failed" | "stopped";
  events: StepEvent[];
  versions: number[];
  error: string | null;
  pictures: Picture[];
  /** Names of the model files attached to the message. */
  models: string[];
  marks: Mark[];
  /** The model file this turn put on the plate. */
  opened: string | null;
};

export type Session = {
  id: string;
  title: string;
  updatedAt: number;
  turns: Turn[];
  versions: Version[];
  selected: number | null;
};

export type ExportFormat = "3mf" | "stl";

export const VIEWS = ["iso", "top", "front", "right", "back", "left", "bottom"] as const;
export type View = (typeof VIEWS)[number];

export type Axis = "x" | "y" | "z";
