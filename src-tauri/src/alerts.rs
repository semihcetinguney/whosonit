//! Decides when an agent needs a notification, and when that notification is no longer needed.

use std::collections::HashMap;

use crate::{
    model::{Agent, Status, Tool},
    settings::Settings,
};

/// An agent can be missing for a moment while its file is being written.
const GONE_MS: i64 = 5_000;

#[derive(Debug, PartialEq)]
pub struct Alert {
    pub id: String,
    pub heading: &'static str,
    /// The name of the agent and its tool. What it asks is left out, because Windows keeps
    /// notifications and can show them on the lock screen.
    pub title: String,
    pub source: &'static str,
}

#[derive(Default)]
pub struct Changes {
    pub new: Vec<Alert>,
    /// Agents that no longer need their notification.
    pub over: Vec<String>,
}

struct Seen {
    status: Status,
    at: i64,
    alerted: bool,
}

#[derive(Default)]
pub struct Alerts {
    /// Since when each tool is followed. What happened before that is old news.
    following: HashMap<Tool, i64>,
    seen: HashMap<String, Seen>,
}

fn heading(agent: &Agent) -> Option<&'static str> {
    match agent.info.status {
        // Codex does not record approvals, so that one is a guess.
        Status::NeedsInput if agent.info.action.starts_with("May need approval") => Some("May need approval"),
        Status::NeedsInput => Some("Needs input"),
        Status::Error => Some("Error"),
        _ => None,
    }
}

impl Alerts {
    pub fn update(&mut self, agents: &[Agent], settings: &Settings, now: i64) -> Changes {
        self.following.retain(|tool, _| settings.shows(*tool));
        for tool in Tool::ALL.into_iter().filter(|t| settings.shows(*t)) {
            self.following.entry(tool).or_insert(now);
        }

        let mut changes = Changes::default();
        for agent in agents {
            let info = &agent.info;
            let before = self.seen.get(&info.id);
            let same = before.is_some_and(|b| b.status == info.status);
            let mut alerted = before.is_some_and(|b| b.alerted);
            if !same {
                if alerted {
                    changes.over.push(info.id.clone());
                }
                let is_new = self
                    .following
                    .get(&agent.source.tool())
                    .is_some_and(|since| info.status_since >= *since);
                let heading = heading(agent).filter(|_| settings.alerts && is_new);
                alerted = heading.is_some();
                changes.new.extend(heading.map(|heading| Alert {
                    id: info.id.clone(),
                    heading,
                    title: info.title.clone(),
                    source: agent.source.name(),
                }));
            }
            let seen = Seen {
                status: info.status,
                at: now,
                alerted,
            };
            self.seen.insert(info.id.clone(), seen);
        }
        self.seen.retain(|id, seen| {
            let gone = now - seen.at >= GONE_MS;
            if gone && seen.alerted {
                changes.over.push(id.clone());
            }
            !gone
        });
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Source, Subagent, Target};

    fn agent(status: Status, since: i64) -> Agent {
        Agent {
            info: Subagent {
                id: "a".into(),
                title: "Fix the menu".into(),
                action: "Asks to run secret things".into(),
                step: None,
                status,
                started_at: 0,
                status_since: since,
            },
            source: Source::CodexApp,
            subagents: vec![],
            target: Target::Nothing,
        }
    }

    /// The number of new notifications and of ones that are over.
    fn count(alerts: &mut Alerts, agents: &[Agent], settings: &Settings, now: i64) -> (usize, usize) {
        let changes = alerts.update(agents, settings, now);
        (changes.new.len(), changes.over.len())
    }

    #[test]
    fn alerts_once_and_clears_it_when_the_agent_continues() {
        let (mut alerts, settings) = (Alerts::default(), Settings::default());
        let mut step = |status, since, now| count(&mut alerts, &[agent(status, since)], &settings, now);
        assert_eq!(step(Status::Working, 100, 100), (0, 0));
        assert_eq!(step(Status::NeedsInput, 200, 200), (1, 0));
        assert_eq!(step(Status::NeedsInput, 250, 300), (0, 0));
        assert_eq!(step(Status::Error, 400, 400), (1, 1));
        assert_eq!(step(Status::Working, 500, 500), (0, 1));
        assert_eq!(step(Status::Done, 600, 600), (0, 0));
    }

    #[test]
    fn says_who_needs_you_but_not_what_it_asks() {
        let mut alerts = Alerts::default();
        alerts.update(&[], &Settings::default(), 0);
        let new = alerts
            .update(&[agent(Status::NeedsInput, 1)], &Settings::default(), 1)
            .new;
        assert_eq!(new.len(), 1);
        assert_eq!((new[0].heading, new[0].title.as_str()), ("Needs input", "Fix the menu"));
        assert!(!format!("{new:?}").contains("secret"));
    }

    #[test]
    fn stays_quiet_about_what_happened_before_it_started_or_a_tool_was_turned_on() {
        let mut alerts = Alerts::default();
        let settings = Settings::default();
        let hidden = Settings {
            hidden_tools: vec![Tool::Codex],
            ..Settings::default()
        };
        assert_eq!(count(&mut alerts, &[agent(Status::Error, 50)], &settings, 100), (0, 0));
        assert_eq!(count(&mut alerts, &[], &hidden, 10_000), (0, 0));
        assert_eq!(
            count(&mut alerts, &[agent(Status::Error, 9_000)], &settings, 20_000),
            (0, 0)
        );
    }

    #[test]
    fn stays_quiet_when_alerts_are_off() {
        let mut alerts = Alerts::default();
        let off = Settings {
            alerts: false,
            ..Settings::default()
        };
        assert_eq!(count(&mut alerts, &[agent(Status::Error, 100)], &off, 100), (0, 0));
        assert_eq!(
            count(&mut alerts, &[agent(Status::Error, 100)], &Settings::default(), 200),
            (0, 0)
        );
    }

    #[test]
    fn a_short_gap_is_not_a_new_alert() {
        let (mut alerts, settings) = (Alerts::default(), Settings::default());
        let waiting = [agent(Status::NeedsInput, 100)];
        assert_eq!(count(&mut alerts, &waiting, &settings, 100), (1, 0));
        assert_eq!(count(&mut alerts, &[], &settings, 1_100), (0, 0));
        assert_eq!(count(&mut alerts, &waiting, &settings, 2_100), (0, 0));
        assert_eq!(count(&mut alerts, &[], &settings, 2_100 + GONE_MS), (0, 1));
    }
}
