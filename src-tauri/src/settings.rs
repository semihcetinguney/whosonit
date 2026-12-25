//! What the user chose, and which errors the user removed from the list. Kept in the folder of the app.

use std::{
    collections::HashMap,
    fs, io,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::model::{Subagent, Tool};

pub const MAX_FINISHED: usize = 10;
/// Removed agents to remember. Older ones have long left the list by themselves.
const MAX_DISMISSED: usize = 200;

/// Mirrored in src/model.ts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub hidden_tools: Vec<Tool>,
    pub show_finished: bool,
    /// How many finished agents stay in the list if they are shown, over all tools together.
    pub finished: usize,
    pub alerts: bool,
    pub sound: bool,
    /// Shows or hides the widget from anywhere, such as "Alt+Shift+W". None is off.
    pub shortcut: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hidden_tools: vec![],
            show_finished: true,
            finished: 3,
            alerts: true,
            sound: false,
            shortcut: Some("Alt+Shift+W".into()),
        }
    }
}

impl Settings {
    pub fn shows(&self, tool: Tool) -> bool {
        !self.hidden_tools.contains(&tool)
    }

    pub fn finished_count(&self) -> usize {
        if self.show_finished {
            self.finished
        } else {
            0
        }
    }

    fn checked(mut self) -> Self {
        self.finished = self.finished.clamp(1, MAX_FINISHED);
        self
    }
}

/// When a removed agent got the status it was removed with. With a newer one it shows up again.
#[derive(Clone, Default)]
pub struct Dismissed(HashMap<String, i64>);

impl Dismissed {
    pub fn has(&self, item: &Subagent) -> bool {
        self.0.get(&item.id) == Some(&item.status_since)
    }

    pub fn add(&mut self, id: String, since: i64) {
        self.0.insert(id, since);
        while self.0.len() > MAX_DISMISSED {
            let oldest = self.0.iter().min_by_key(|(_, since)| **since).map(|(id, _)| id.clone());
            self.0.remove(&oldest.unwrap_or_default());
        }
    }
}

#[derive(Default)]
struct State {
    settings: Settings,
    dismissed: Dismissed,
}

pub struct Store {
    folder: Option<PathBuf>,
    state: Mutex<State>,
}

const SETTINGS: &str = "settings.json";
const DISMISSED: &str = "dismissed.json";

impl Store {
    /// A file that is missing or damaged counts as empty.
    pub fn load(folder: Option<PathBuf>) -> Self {
        fn read<T: DeserializeOwned + Default>(folder: &Option<PathBuf>, name: &str) -> T {
            let bytes = folder.as_ref().and_then(|f| fs::read(f.join(name)).ok());
            bytes.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }
        let state = State {
            settings: read::<Settings>(&folder, SETTINGS).checked(),
            dismissed: Dismissed(read(&folder, DISMISSED)),
        };
        Self {
            folder,
            state: Mutex::new(state),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    pub fn dismissed(&self) -> Dismissed {
        self.lock().dismissed.clone()
    }

    pub fn set_settings(&self, settings: Settings) -> io::Result<Settings> {
        let settings = settings.checked();
        let mut state = self.lock();
        self.write(SETTINGS, &settings)?;
        state.settings = settings.clone();
        Ok(settings)
    }

    pub fn dismiss(&self, id: String, since: i64) -> io::Result<()> {
        let mut state = self.lock();
        state.dismissed.add(id, since);
        self.write(DISMISSED, &state.dismissed.0)
    }

    /// Writes next to the file first, so that a crash can't leave half a file behind.
    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let Some(folder) = &self.folder else { return Ok(()) };
        fs::create_dir_all(folder)?;
        let new = folder.join(format!("{name}.new"));
        fs::write(&new, serde_json::to_vec_pretty(value)?)?;
        fs::rename(new, folder.join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_choices_and_removed_agents() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Some(dir.path().join("new"));
        let store = Store::load(folder.clone());
        assert_eq!(store.settings(), Settings::default());
        let chosen = Settings {
            hidden_tools: vec![Tool::Codex],
            show_finished: false,
            finished: 99,
            shortcut: None,
            ..Settings::default()
        };
        store.set_settings(chosen).unwrap();
        store.dismiss("a".into(), 5).unwrap();

        let store = Store::load(folder);
        let settings = store.settings();
        assert_eq!(settings.finished, MAX_FINISHED);
        assert_eq!(settings.finished_count(), 0);
        assert_eq!(settings.shortcut, None);
        assert!(!settings.shows(Tool::Codex) && settings.shows(Tool::Copilot));
        assert_eq!(store.dismissed().0.get("a"), Some(&5));
    }

    #[test]
    fn a_damaged_or_older_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let load = |text: &str| {
            fs::write(dir.path().join(SETTINGS), text).unwrap();
            Store::load(Some(dir.path().into())).settings()
        };
        assert_eq!(load("{\"finis"), Settings::default());
        let older = load("{\"sound\": true}");
        assert!(older.sound && older.alerts && older.finished_count() == 3);
    }

    #[test]
    fn forgets_the_oldest_removed_agents() {
        let mut dismissed = Dismissed::default();
        for i in 0..=MAX_DISMISSED {
            dismissed.add(i.to_string(), i as i64);
        }
        assert_eq!(dismissed.0.len(), MAX_DISMISSED);
        assert!(!dismissed.0.contains_key("0"));
    }
}
