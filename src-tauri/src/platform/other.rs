use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use super::Process;
use crate::geometry::Rect;

pub fn set_bounds(window: &WebviewWindow, rect: Rect) -> tauri::Result<()> {
    window.set_size(PhysicalSize::new(rect.width, rect.height))?;
    window.set_position(PhysicalPosition::new(rect.x, rect.y))
}

/// Not built yet outside Windows. `started` is only known there.
pub fn is_running(_pid: u32, _started: Option<u64>) -> bool {
    true
}

pub fn focus_window_of(_pid: u32, _title: &str) -> bool {
    false
}

/// None means that it is not known what is running.
pub fn processes_named(_name: &str) -> Option<Vec<Process>> {
    None
}

pub fn open_link(_url: &str) -> bool {
    false
}
