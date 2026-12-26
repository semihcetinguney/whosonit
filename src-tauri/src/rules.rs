//! Which agents the widget shows.

use crate::{
    model::{Agent, Status, Subagent},
    settings::Dismissed,
};

const ERROR_VISIBLE_MS: i64 = 60 * 60 * 1000;

fn is_active(item: &Subagent, now: i64) -> bool {
    match item.status {
        Status::NeedsInput | Status::Working => true,
        Status::Error => now - item.status_since < ERROR_VISIBLE_MS,
        Status::Done | Status::Stopped => false,
    }
}

/// Active agents, longest running first, and then the last few that finished, latest first.
/// Stopped agents, old errors and errors that the user removed are left out. The widget itself groups the
/// active ones by status.
pub fn visible(agents: Vec<Agent>, now: i64, finished: usize, dismissed: &Dismissed) -> Vec<Agent> {
    let (mut done, mut active): (Vec<_>, Vec<_>) = agents.into_iter().partition(|a| a.info.status == Status::Done);
    active.retain(|a| is_active(&a.info, now));
    active.retain(|a| a.info.status != Status::Error || !dismissed.has(&a.info));
    for agent in &mut active {
        agent.subagents.retain(|s| is_active(s, now));
    }
    active.sort_by_key(|a| a.info.started_at);

    done.sort_by_key(|a| std::cmp::Reverse(a.info.status_since));
    done.truncate(finished);
    for agent in &mut done {
        agent.subagents.clear();
    }
    active.append(&mut done);
    active
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Source, Target};

    fn item(id: &str, status: Status, since: i64) -> Subagent {
        Subagent {
            id: id.into(),
            title: id.into(),
            action: String::new(),
            step: None,
            status,
            started_at: since,
            status_since: since,
        }
    }

    fn agent(id: &str, status: Status, since: i64, subagents: Vec<Subagent>) -> Agent {
        Agent {
            info: item(id, status, since),
            source: Source::CodexApp,
            subagents,
            target: Target::Nothing,
        }
    }

    fn visible(agents: Vec<Agent>, now: i64) -> Vec<Agent> {
        super::visible(agents, now, 3, &Dismissed::default())
    }

    fn ids(agents: &[Agent]) -> Vec<&str> {
        agents.iter().map(|a| a.info.id.as_str()).collect()
    }

    #[test]
    fn hides_stopped_agents_and_finished_subagents() {
        let subs = vec![item("s1", Status::Done, 0), item("s2", Status::Working, 0)];
        let shown = visible(
            vec![
                agent("stopped", Status::Stopped, 0, vec![]),
                agent("working", Status::Working, 0, subs),
            ],
            10,
        );
        assert_eq!(ids(&shown), ["working"]);
        assert_eq!(shown[0].subagents.len(), 1);
        assert_eq!(shown[0].subagents[0].id, "s2");
    }

    #[test]
    fn puts_the_last_three_finished_agents_at_the_end() {
        let mut agents: Vec<_> = [("a", 1), ("b", 4), ("c", 2), ("d", 3)]
            .map(|(id, since)| agent(id, Status::Done, since, vec![item("s", Status::Working, 0)]))
            .into();
        agents.push(agent("busy", Status::Working, 9, vec![]));
        let shown = visible(agents, 10);
        assert_eq!(ids(&shown), ["busy", "b", "d", "c"]);
        assert!(shown[1].subagents.is_empty());
    }

    #[test]
    fn leaves_out_removed_errors_until_something_new_happens() {
        let mut dismissed = Dismissed::default();
        for (id, since) in [("error", 5), ("asks", 5), ("again", 4)] {
            dismissed.add(id.into(), since);
        }
        let agents = || {
            vec![
                agent("done", Status::Done, 5, vec![]),
                agent("older", Status::Done, 3, vec![]),
                agent("error", Status::Error, 5, vec![]),
                agent("asks", Status::NeedsInput, 5, vec![]),
                agent("again", Status::Error, 5, vec![]),
            ]
        };
        let shown = super::visible(agents(), 10, 2, &dismissed);
        assert_eq!(ids(&shown), ["asks", "again", "done", "older"]);
        let shown = super::visible(agents(), 10, 0, &dismissed);
        assert_eq!(ids(&shown), ["asks", "again"]);
    }

    #[test]
    fn clears_errors_after_an_hour() {
        let agents = || vec![agent("e", Status::Error, 0, vec![])];
        assert_eq!(visible(agents(), ERROR_VISIBLE_MS - 1).len(), 1);
        assert!(visible(agents(), ERROR_VISIBLE_MS).is_empty());
    }

    #[test]
    fn keeps_long_running_agents_and_sorts_oldest_first() {
        let shown = visible(
            vec![
                agent("new", Status::Working, 500, vec![]),
                agent("old", Status::NeedsInput, 0, vec![]),
            ],
            10 * ERROR_VISIBLE_MS,
        );
        assert_eq!(ids(&shown), ["old", "new"]);
    }
}
