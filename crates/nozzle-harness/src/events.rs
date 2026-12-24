use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agents::AgentChoice;
use crate::cad::Assembly;
use crate::critique::Critique;
use crate::customize::ColorParam;
use crate::mesh::{MeshBuffers, MeshReport};
use crate::spec::{Bed, Param, Spec};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobRequest {
    pub prompt: String,
    pub bed: Bed,
    pub out_dir: String,
    /// Where agent adapters are kept.
    pub data_dir: String,
    /// The agent that writes the part. Without one, the built-in rules do.
    pub agent: Option<AgentChoice>,
    /// The part a follow-up message refers to.
    pub base: Option<Spec>,
    /// OpenSCAD source of that part, which exists even when it has no spec.
    pub base_source: Option<String>,
    /// Earlier messages about the part, oldest first.
    pub history: Vec<Exchange>,
    /// Direct size changes to `base`, keyed by `Param::key`.
    pub params: BTreeMap<String, f64>,
    /// Direct colour changes to the part, keyed by `ColorParam::key`.
    pub colors: BTreeMap<String, String>,
    /// Pictures the user attached to this message or an earlier one.
    pub pictures: Vec<Picture>,
    /// Model files attached to the message, by the names they are imported by.
    pub models: Vec<String>,
    /// Places on the part that the user pointed at.
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// A model file to put on the plate as it is.
    pub open: Option<String>,
    /// Apply the suggested fix for `base` instead of reading a prompt.
    pub fix: bool,
    /// Number given to the first version this job builds.
    pub first_attempt: u32,
    pub max_attempts: u32,
}

/// An image encoded as base64.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Picture {
    pub mime: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exchange {
    pub user: String,
    pub reply: String,
}

/// A place on the part that the user pointed at.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mark {
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub part: Option<String>,
    pub centre: [f64; 3],
    #[serde(default)]
    pub normal: Option<[f64; 3]>,
    pub size: [f64; 3],
    #[serde(default)]
    pub picture: Option<Picture>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Connecting,
    Writing,
    Correcting,
    Reviewing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    pub attempt: u32,
    pub reason: String,
    pub summary: String,
    /// Missing when an agent wrote the part.
    pub spec: Option<Spec>,
    pub params: Vec<Param>,
    #[serde(default)]
    pub colors: Vec<ColorParam>,
    pub changes: Vec<String>,
    pub source: String,
    pub report: MeshReport,
    pub critique: Critique,
    /// PNG encoded as base64.
    pub thumbnail: String,
    pub mesh: MeshBuffers,
    /// How the parts go together, when the source describes it.
    #[serde(default)]
    pub assembly: Option<Assembly>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HarnessEvent {
    AttemptStarted {
        attempt: u32,
        reason: String,
    },
    AgentActivity {
        attempt: u32,
        agent: String,
        activity: Activity,
    },
    /// A piece of the agent's reply or reasoning as it is written.
    AgentText {
        attempt: u32,
        thought: bool,
        text: String,
    },
    /// The part as far as it is written. It replaces the one before it.
    PartGrew {
        attempt: u32,
        mesh: MeshBuffers,
        /// The parts are shown put together, not laid out for printing.
        assembled: bool,
        /// Parts and features finished so far that the part did not have before.
        added: Vec<String>,
    },
    /// What the agent said, without its code.
    AgentMessage {
        attempt: u32,
        message: String,
    },
    ToolRefused {
        attempt: u32,
        tool: String,
    },
    SpecParsed {
        attempt: u32,
        summary: String,
        spec: Option<Spec>,
        params: Vec<Param>,
        changes: Vec<String>,
    },
    CodeGenerated {
        attempt: u32,
        language: String,
        source: String,
    },
    CompileOk {
        attempt: u32,
        triangles: usize,
        millis: u64,
    },
    CompileErr {
        attempt: u32,
        message: String,
    },
    AssemblyChecked {
        attempt: u32,
        parts: Vec<String>,
        moves: bool,
        /// One sentence for each pair of parts that run into each other.
        clashes: Vec<String>,
    },
    MeshReport {
        attempt: u32,
        report: MeshReport,
    },
    VisionCritique {
        attempt: u32,
        critique: Critique,
    },
    ArtifactReady {
        attempt: u32,
        kind: String,
        path: String,
        bytes: u64,
    },
    VersionReady {
        version: Box<Version>,
    },
    NeedsInput {
        message: String,
        suggestions: Vec<String>,
    },
    JobFinished {
        attempts: u32,
        ok: bool,
        stopped: bool,
        message: String,
    },
}

impl HarnessEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AttemptStarted { .. } => "attempt_started",
            Self::AgentActivity { .. } => "agent_activity",
            Self::AgentText { .. } => "agent_text",
            Self::PartGrew { .. } => "part_grew",
            Self::AgentMessage { .. } => "agent_message",
            Self::ToolRefused { .. } => "tool_refused",
            Self::SpecParsed { .. } => "spec_parsed",
            Self::CodeGenerated { .. } => "code_generated",
            Self::CompileOk { .. } => "compile_ok",
            Self::CompileErr { .. } => "compile_err",
            Self::AssemblyChecked { .. } => "assembly_checked",
            Self::MeshReport { .. } => "mesh_report",
            Self::VisionCritique { .. } => "vision_critique",
            Self::ArtifactReady { .. } => "artifact_ready",
            Self::VersionReady { .. } => "version_ready",
            Self::NeedsInput { .. } => "needs_input",
            Self::JobFinished { .. } => "job_finished",
        }
    }
}
