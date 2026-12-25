use tauri::AppHandle;

use crate::alerts::Alert;

/// Not built yet for this system.
pub fn notify(
    _app: &AppHandle,
    _alert: &Alert,
    _sound: bool,
    _clicked: impl Fn() + Send + 'static,
) -> Result<(), String> {
    Err("notifications are not built yet for this system".into())
}

pub fn clear_notification(_app: &AppHandle, _id: &str) {}
