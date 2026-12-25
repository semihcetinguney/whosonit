use std::{
    collections::HashMap,
    fs,
    sync::{LazyLock, Mutex, MutexGuard, Once},
};

use tauri::{AppHandle, Manager};
use windows::{
    core::{Result, HSTRING},
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
};

use crate::alerts::Alert;

const GROUP: &str = "agents";

/// The notifications on screen or in the notification center, by agent. A click only reaches us
/// while we hold on to them.
fn shown() -> MutexGuard<'static, HashMap<String, ToastNotification>> {
    static SHOWN: LazyLock<Mutex<HashMap<String, ToastNotification>>> = LazyLock::new(Mutex::default);
    SHOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Windows only shows notifications of apps that it knows. An app without an installer has to say who it is.
fn introduce(app: &AppHandle) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let name = &app.package_info().name;
        let icon = app.path().app_local_data_dir().ok().and_then(|folder| {
            let file = folder.join("notification.png");
            fs::create_dir_all(folder).ok()?;
            fs::write(&file, include_bytes!("../../icons/128x128.png")).ok()?;
            Some(file)
        });
        let result = windows_registry::CURRENT_USER
            .create(format!(
                "Software\\Classes\\AppUserModelId\\{}",
                app.config().identifier
            ))
            .and_then(|key| {
                key.set_string("DisplayName", name)?;
                icon.map_or(Ok(()), |file| key.set_string("IconUri", file.to_string_lossy()))
            });
        if let Err(error) = result {
            eprintln!("could not register for notifications: {error}");
        }
    });
}

fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            // XML can't hold these at all.
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => safe.push(' '),
            c => safe.push(c),
        }
    }
    safe
}

fn content(alert: &Alert, sound: bool) -> String {
    let audio = if sound {
        "<audio src=\"ms-winsoundevent:Notification.Default\"/>"
    } else {
        "<audio silent=\"true\"/>"
    };
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text><text>{}</text></binding></visual>{audio}</toast>",
        escape(alert.heading),
        escape(&alert.title),
        escape(alert.source),
    )
}

pub fn notify(
    app: &AppHandle,
    alert: &Alert,
    sound: bool,
    clicked: impl Fn() + Send + 'static,
) -> std::result::Result<(), String> {
    introduce(app);
    let show = || -> Result<()> {
        let xml = XmlDocument::new()?;
        xml.LoadXml(&HSTRING::from(content(alert, sound)))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.SetTag(&HSTRING::from(&alert.id))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        toast.SetExpiresOnReboot(true)?;
        toast.Activated(&TypedEventHandler::new(move |_, _| {
            clicked();
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(&app.config().identifier))?.Show(&toast)?;
        shown().insert(alert.id.clone(), toast);
        Ok(())
    };
    show().map_err(|e| e.to_string())
}

pub fn clear_notification(app: &AppHandle, id: &str) {
    if shown().remove(id).is_none() {
        return;
    }
    let clear = || -> Result<()> {
        ToastNotificationManager::History()?.RemoveGroupedTagWithId(
            &HSTRING::from(id),
            &HSTRING::from(GROUP),
            &HSTRING::from(&app.config().identifier),
        )
    };
    // It fails if the user already removed it.
    let _ = clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_can_hold_any_text() {
        let alert = Alert {
            id: "a".into(),
            heading: "Error",
            title: "</text> & \"quotes\" \u{1b}[0m 'é'".into(),
            source: "Codex CLI",
        };
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(&HSTRING::from(content(&alert, true))).unwrap();
        let texts = xml.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        assert_eq!(texts.Length().unwrap(), 3);
        let title = texts.Item(1).unwrap().InnerText().unwrap().to_string();
        assert_eq!(title, "</text> & \"quotes\"  [0m 'é'");
    }
}
