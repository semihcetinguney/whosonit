//! What the widget knows about an agent. Mirrored in src/model.ts.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NeedsInput,
    Error,
    Working,
    Done,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    ClaudeCodeTab,
    ClaudeCodeTerminal,
    CodexApp,
    CodexCli,
    CopilotApp,
    CopilotCli,
}

impl Source {
    pub fn tool(self) -> Tool {
        match self {
            Source::ClaudeCodeTab | Source::ClaudeCodeTerminal => Tool::ClaudeCode,
            Source::CodexApp | Source::CodexCli => Tool::Codex,
            Source::CopilotApp | Source::CopilotCli => Tool::Copilot,
        }
    }

    /// Keep these in step with SOURCE_NAMES in src/model.ts.
    pub fn name(self) -> &'static str {
        match self {
            Source::ClaudeCodeTab => "Claude Code tab",
            Source::ClaudeCodeTerminal => "Claude Code terminal",
            Source::CodexApp => "Codex app",
            Source::CodexCli => "Codex CLI",
            Source::CopilotApp => "Copilot app",
            Source::CopilotCli => "Copilot CLI",
        }
    }
}

/// What the user can turn on or off in the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    ClaudeCode,
    Codex,
    Copilot,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::ClaudeCode, Tool::Codex, Tool::Copilot];
}

/// How far an agent is in its own to-do list, such as step 5 of 9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub number: usize,
    pub total: usize,
}

/// Times are in milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subagent {
    pub id: String,
    pub title: String,
    pub action: String,
    /// None if the agent keeps no to-do list, or does not record it.
    pub step: Option<Step>,
    pub status: Status,
    pub started_at: i64,
    pub status_since: i64,
}

/// What opens when the user clicks an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A made-up agent has nothing to open.
    Nothing,
    /// The window that this process runs in.
    Window { pid: u32 },
    /// A link that opens the chat in its own app.
    Link { url: String },
    /// A finished agent whose session is closed.
    Closed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    #[serde(flatten)]
    pub info: Subagent,
    pub source: Source,
    pub subagents: Vec<Subagent>,
    /// Stays in Rust. The widget only sends back the id.
    #[serde(skip)]
    pub target: Target,
}
