//! Everything that differs between operating systems.

/// A running program, as far as we need to know it.
#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    /// In milliseconds since 1970. Zero if we may not see it.
    pub started_at: i64,
    /// File name of the program that started this one. None if that is closed.
    pub parent: Option<String>,
}

/// Shows a notification from this app. A new one for the same agent replaces the old one.
pub use notifications::{clear_notification, notify};

#[cfg(windows)]
#[path = "windows_notifications.rs"]
mod notifications;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{focus_window_of, is_running, open_link, processes_named, set_bounds};

#[cfg(not(windows))]
#[path = "other_notifications.rs"]
mod notifications;
#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::{focus_window_of, is_running, open_link, processes_named, set_bounds};
