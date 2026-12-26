//! The to-do list that an agent keeps, reduced to how far each step is. The text of the steps is not kept.

use crate::model::Step;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Active,
    Done,
}

impl State {
    /// The names that the tools use in their lists.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "pending" | "blocked" => Some(State::Open),
            "in_progress" => Some(State::Active),
            "completed" | "done" => Some(State::Done),
            _ => None,
        }
    }
}

/// Each step with its id, in the order of the list. Lists that are always written as a whole have no ids.
#[derive(Debug, Default, PartialEq)]
pub struct Steps(Vec<(String, State)>);

impl Steps {
    pub fn whole(states: impl IntoIterator<Item = State>) -> Self {
        Self(states.into_iter().map(|state| (String::new(), state)).collect())
    }

    /// Adds steps at the end. After a finished list they are the start of a new one.
    pub fn add(&mut self, steps: Vec<(String, State)>) {
        if self.0.iter().all(|(_, state)| *state == State::Done) {
            self.0.clear();
        }
        self.0.retain(|(id, _)| steps.iter().all(|(new, _)| new != id));
        self.0.extend(steps);
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.iter().any(|(known, _)| known == id)
    }

    /// Changes the steps that match, or removes them if there is no new state.
    pub fn change(&mut self, matches: impl Fn(&str, State) -> bool, to: Option<State>) {
        match to {
            Some(to) => {
                for (id, state) in &mut self.0 {
                    if matches(id, *state) {
                        *state = to;
                    }
                }
            }
            None => self.0.retain(|(id, state)| !matches(id, *state)),
        }
    }

    /// The step the agent is on: the active one, or else the first that is not done.
    /// None without a list, and when everything is done.
    pub fn current(&self) -> Option<Step> {
        let first = |wanted: fn(State) -> bool| self.0.iter().position(|(_, state)| wanted(*state));
        let at = first(|s| s == State::Active).or_else(|| first(|s| s == State::Open))?;
        Some(Step {
            number: at + 1,
            total: self.0.len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use State::{Active, Done, Open};

    fn current(states: &[State]) -> Option<(usize, usize)> {
        let step = Steps::whole(states.iter().copied()).current()?;
        Some((step.number, step.total))
    }

    #[test]
    fn is_on_the_active_step_or_the_first_open_one() {
        assert_eq!(
            current(&[Done, Done, Done, Done, Active, Open, Open, Open, Open]),
            Some((5, 9))
        );
        assert_eq!(current(&[Done, Open, Open]), Some((2, 3)));
        assert_eq!(current(&[Open, Active, Done]), Some((2, 3)));
        assert_eq!(current(&[Done, Done]), None);
        assert_eq!(current(&[]), None);
    }

    #[test]
    fn a_step_added_after_a_finished_list_starts_a_new_one() {
        let mut steps = Steps::default();
        steps.add(vec![("1".into(), Open)]);
        steps.add(vec![("2".into(), Open)]);
        assert_eq!(steps.current(), Some(Step { number: 1, total: 2 }));
        steps.change(|_, _| true, Some(Done));
        steps.add(vec![("3".into(), Open)]);
        assert_eq!(steps.current(), Some(Step { number: 1, total: 1 }));
        steps.change(|id, _| id == "3", None);
        assert_eq!(steps.current(), None);
    }
}
