//! One reader per tool. A reader that fails only loses its own agents.

pub mod claude;
pub mod codex;
mod command;
pub mod copilot;
mod jsonl;
pub mod sample;
mod steps;
mod text;
mod tokens;

use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::model::{Agent, Tool};

pub trait Reader: Send + Sync {
    fn name(&self) -> &'static str;
    /// The tool that this reader belongs to. Made-up agents can be of any tool.
    fn tool(&self) -> Option<Tool>;
    fn read(&self, now: i64) -> Result<Vec<Agent>, String>;
}

/// The files of a tool that is turned off are not opened at all.
pub fn read_all(readers: &[Box<dyn Reader>], now: i64, is_on: impl Fn(Tool) -> bool) -> Vec<Agent> {
    let mut agents = Vec::new();
    for reader in readers.iter().filter(|r| r.tool().is_none_or(&is_on)) {
        match catch_unwind(AssertUnwindSafe(|| reader.read(now))) {
            Ok(Ok(found)) => agents.extend(found),
            Ok(Err(error)) => eprintln!("{} reader failed: {error}", reader.name()),
            Err(_) => eprintln!("{} reader crashed", reader.name()),
        }
    }
    agents.retain(|a| is_on(a.source.tool()));
    agents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readers::sample::{SampleReader, Scene};

    struct Failing;
    impl Reader for Failing {
        fn name(&self) -> &'static str {
            "failing"
        }
        fn tool(&self) -> Option<Tool> {
            Some(Tool::Codex)
        }
        fn read(&self, _: i64) -> Result<Vec<Agent>, String> {
            Err("broken file".into())
        }
    }

    struct Crashing;
    impl Reader for Crashing {
        fn name(&self) -> &'static str {
            "crashing"
        }
        fn tool(&self) -> Option<Tool> {
            Some(Tool::Copilot)
        }
        fn read(&self, _: i64) -> Result<Vec<Agent>, String> {
            panic!("bug in this reader")
        }
    }

    #[test]
    fn a_broken_reader_does_not_affect_the_others() {
        let sample = SampleReader::new(0);
        sample.set_scene(Scene::Busy, 0);
        let expected = sample.read(0).unwrap().len();
        let readers: Vec<Box<dyn Reader>> = vec![Box::new(Failing), Box::new(Crashing), Box::new(sample)];
        assert!(expected > 0);
        assert_eq!(read_all(&readers, 0, |_| true).len(), expected);
    }

    #[test]
    fn a_tool_that_is_off_is_not_read() {
        struct MustNotRead;
        impl Reader for MustNotRead {
            fn name(&self) -> &'static str {
                "off"
            }
            fn tool(&self) -> Option<Tool> {
                Some(Tool::Codex)
            }
            fn read(&self, _: i64) -> Result<Vec<Agent>, String> {
                unreachable!("this tool is off")
            }
        }
        let sample = SampleReader::new(0);
        sample.set_scene(Scene::Busy, 0);
        let readers: Vec<Box<dyn Reader>> = vec![Box::new(MustNotRead), Box::new(sample)];
        let agents = read_all(&readers, 0, |t| t != Tool::Codex);
        assert!(!agents.is_empty());
        assert!(agents.iter().all(|a| a.source.tool() != Tool::Codex));
    }
}
