//! Made-up agents, for trying the widget without starting real ones. Off unless picked in the tray menu.

use std::sync::{Arc, Mutex};

use super::Reader;
use crate::model::{Agent, Source, Status, Step, Subagent, Target, Tool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// Every status at once, including ones the widget must hide.
    Busy,
    Working,
    None,
    /// One agent that moves through every status, over and over.
    Changing,
}

impl Scene {
    pub const ALL: [(Scene, &'static str, &'static str); 4] = [
        (Scene::None, "scene-none", "Off"),
        (Scene::Busy, "scene-busy", "Needs you"),
        (Scene::Working, "scene-working", "All working"),
        (Scene::Changing, "scene-changing", "Changing every 6 seconds"),
    ];
}

const STEP_MS: i64 = 6_000;
const MINUTE: i64 = 60_000;

#[derive(Clone)]
pub struct SampleReader {
    /// The scene and when it started.
    current: Arc<Mutex<(Scene, i64)>>,
}

impl SampleReader {
    pub fn new(now: i64) -> Self {
        Self {
            current: Arc::new(Mutex::new((Scene::None, now))),
        }
    }

    pub fn set_scene(&self, scene: Scene, now: i64) {
        *self.current.lock().unwrap() = (scene, now);
    }
}

impl Reader for SampleReader {
    fn name(&self) -> &'static str {
        "sample"
    }

    fn tool(&self) -> Option<Tool> {
        None
    }

    fn read(&self, now: i64) -> Result<Vec<Agent>, String> {
        let (scene, start) = *self.current.lock().unwrap();
        Ok(match scene {
            Scene::Busy => [needing_you(start), working(start), finished(start), hidden(start)].concat(),
            Scene::Working => [working(start), finished(start)].concat(),
            Scene::None => vec![],
            Scene::Changing => [vec![changing(start, now)], working(start), finished(start)].concat(),
        })
    }
}

fn info(id: &str, status: Status, title: &str, action: &str, started_at: i64, status_since: i64) -> Subagent {
    Subagent {
        id: id.into(),
        title: title.into(),
        action: action.into(),
        step: None,
        status,
        started_at,
        status_since,
    }
}

fn on_step(number: usize, total: usize, info: Subagent) -> Subagent {
    let step = Some(Step { number, total });
    Subagent { step, ..info }
}

fn agent(info: Subagent, source: Source) -> Agent {
    Agent {
        info,
        source,
        subagents: vec![],
        target: Target::Nothing,
    }
}

fn needing_you(t: i64) -> Vec<Agent> {
    let reset = info(
        "reset",
        Status::NeedsInput,
        "Add password reset page",
        "Asks to create reset.html",
        t - 134_000,
        t - 20_000,
    );
    let images = info(
        "images",
        Status::NeedsInput,
        "Upgrade the image library",
        "May need approval to run a command",
        t - 48_000,
        t - 9_000,
    );
    let docs = info(
        "docs",
        Status::Error,
        "Update the API docs",
        "Usage limit reached",
        t - 14 * MINUTE,
        t - 6 * MINUTE,
    );
    vec![
        agent(on_step(2, 4, reset), Source::CopilotCli),
        agent(images, Source::CodexCli),
        agent(on_step(3, 6, docs), Source::CopilotApp),
    ]
}

fn working(t: i64) -> Vec<Agent> {
    let tests = info(
        "tests",
        Status::Working,
        "Fix failing checkout tests",
        "Editing cart.test.ts",
        t - 761_000,
        t - 761_000,
    );
    let dates = info(
        "dates",
        Status::Working,
        "Tidy up the date helpers",
        "Running tests",
        t - 215_000,
        t - 215_000,
    );
    let search = info(
        "search",
        Status::Working,
        "Speed up product search",
        "Reading search.ts",
        t - 95_000,
        t - 95_000,
    );
    let subagents = vec![
        info(
            "tests-1",
            Status::Working,
            "Review the fix",
            "Reading cart.ts",
            t - 52_000,
            t - 52_000,
        ),
        info(
            "tests-2",
            Status::Working,
            "Find flaky tests",
            "Running tests",
            t - 31_000,
            t - 31_000,
        ),
    ];
    vec![
        Agent {
            subagents,
            ..agent(on_step(5, 9, tests), Source::ClaudeCodeTab)
        },
        agent(dates, Source::ClaudeCodeTerminal),
        agent(on_step(1, 3, search), Source::CodexApp),
    ]
}

fn finished(t: i64) -> Vec<Agent> {
    let done = |id: &str, title: &str, action: &str, minutes: i64, source| {
        let at = t - minutes * MINUTE;
        agent(info(id, Status::Done, title, action, at - 3 * MINUTE, at), source)
    };
    vec![
        done(
            "menu",
            "Fix the mobile menu",
            "The menu closes again when you tap a link.",
            4,
            Source::ClaudeCodeTab,
        ),
        done(
            "currency",
            "Add a currency picker",
            "Prices now show in euros, dollars and pounds.",
            52,
            Source::CodexApp,
        ),
        done(
            "lint",
            "Clean up lint warnings",
            "All 14 warnings are gone.",
            190,
            Source::CopilotCli,
        ),
    ]
}

/// The widget must never show these.
fn hidden(t: i64) -> Vec<Agent> {
    let done = info(
        "done",
        Status::Done,
        "HIDDEN: fourth to finish",
        "",
        t - 300 * MINUTE,
        t - 290 * MINUTE,
    );
    let stopped = info(
        "stopped",
        Status::Stopped,
        "HIDDEN: stopped",
        "",
        t - 9 * MINUTE,
        t - MINUTE,
    );
    let old_error = info(
        "old-error",
        Status::Error,
        "HIDDEN: old error",
        "",
        t - 95 * MINUTE,
        t - 61 * MINUTE,
    );
    vec![
        agent(done, Source::CodexApp),
        agent(stopped, Source::ClaudeCodeTab),
        agent(old_error, Source::CopilotCli),
    ]
}

fn changing(start: i64, now: i64) -> Agent {
    let step = (now - start).max(0) / STEP_MS;
    let round = start + step / 4 * 4 * STEP_MS;
    let (status, action) = match step % 4 {
        0 => (Status::Working, "Editing invoice.ts"),
        1 => (Status::NeedsInput, "Asks to run the tests"),
        2 => (Status::Error, "Connection lost"),
        _ => (Status::Done, "Invoices can be downloaded as PDF."),
    };
    agent(
        info(
            "changing",
            status,
            "Add invoice export",
            action,
            round,
            start + step * STEP_MS,
        ),
        Source::CodexApp,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rules::visible, settings::Dismissed};

    #[test]
    fn hidden_samples_stay_hidden() {
        let shown = visible(
            {
                let sample = SampleReader::new(0);
                assert!(sample.read(0).unwrap().is_empty());
                sample.set_scene(Scene::Busy, 0);
                sample.read(0).unwrap()
            },
            0,
            3,
            &Dismissed::default(),
        );
        assert_eq!(shown.len(), 9);
        assert!(shown.iter().all(|a| !a.info.title.starts_with("HIDDEN")));
    }

    #[test]
    fn the_changing_agent_goes_through_every_status_and_starts_over() {
        let status = |now| changing(0, now).info.status;
        assert_eq!(status(0), Status::Working);
        assert_eq!(status(STEP_MS), Status::NeedsInput);
        assert_eq!(status(2 * STEP_MS), Status::Error);
        assert_eq!(status(3 * STEP_MS), Status::Done);
        assert_eq!(status(4 * STEP_MS), Status::Working);
        assert_eq!(changing(0, 4 * STEP_MS).info.started_at, 4 * STEP_MS);
    }
}
