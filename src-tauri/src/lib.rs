mod alerts;
mod geometry;
mod model;
mod platform;
mod readers;
mod rules;
mod settings;
mod tray;
mod window;

use std::{
    sync::Arc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use alerts::Alerts;
use geometry::Side;
use model::{Agent, Target};
use readers::{
    claude::ClaudeReader, codex::CodexReader, copilot::CopilotReader, read_all, sample::SampleReader, Reader,
};
use settings::{Settings, Store};
use window::Placement;

const REFRESH: Duration = Duration::from_secs(1);

struct Readers(Arc<Vec<Box<dyn Reader>>>);

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn current_agents(app: &AppHandle) -> Vec<Agent> {
    let now = now();
    let store = app.state::<Store>();
    let settings = store.settings();
    let agents = read_all(&app.state::<Readers>().0, now, |tool| settings.shows(tool));
    rules::visible(agents, now, settings.finished_count(), &store.dismissed())
}

#[tauri::command(async)]
fn get_agents(app: AppHandle) -> Vec<Agent> {
    current_agents(&app)
}

/// Removes an error from the list, until something new happens in it.
#[tauri::command(async)]
fn dismiss_agent(store: State<Store>, id: String, since: i64) -> Result<(), String> {
    store.dismiss(id, since).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(store: State<Store>) -> Settings {
    store.settings()
}

#[tauri::command(async)]
fn set_settings(app: AppHandle, settings: Settings) -> Result<Settings, String> {
    let store = app.state::<Store>();
    let before = store.settings().shortcut;
    let after = settings.shortcut.clone();
    if before != after {
        // The new one first, so that the old one keeps working if another app already uses the new one.
        if let Some(keys) = &after {
            register(&app, keys)?;
        }
        if let Some(keys) = &before {
            // It may never have been registered, if another app had it.
            let _ = app.global_shortcut().unregister(system_keys(keys).as_str());
        }
    }
    store.set_settings(settings).map_err(|e| e.to_string())
}

fn system_keys(keys: &str) -> String {
    keys.replace("Win+", "Super+").replace("Cmd+", "Super+")
}

fn register(app: &AppHandle, keys: &str) -> Result<(), String> {
    app.global_shortcut()
        .on_shortcut(system_keys(keys).as_str(), |app, _, event| {
            if event.state == ShortcutState::Pressed {
                tray::toggle(app);
            }
        })
        .map_err(|e| e.to_string())
}

/// Whether the shortcut works. It does not if another app already uses the same keys.
#[tauri::command(async)]
fn shortcut_works(app: AppHandle) -> bool {
    let keys = app.state::<Store>().settings().shortcut;
    keys.is_none_or(|keys| app.global_shortcut().is_registered(system_keys(&keys).as_str()))
}

#[tauri::command]
fn set_size(window: WebviewWindow, width: f64, height: f64) -> Result<Side, String> {
    window::set_size(&window, width, height).map_err(|e| e.to_string())
}

#[tauri::command]
fn drag_ended(window: WebviewWindow) -> Result<Side, String> {
    window::apply(&window).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Opened {
    Yes,
    /// The window is gone, or could not be found.
    NotFound,
    /// The agent finished and its session is closed.
    Closed,
    MadeUp,
}

/// Shows the user where an agent is running. Never sends anything to the agent.
#[tauri::command(async)]
fn open_agent(app: AppHandle, id: String) -> Opened {
    let Some(agent) = current_agents(&app).into_iter().find(|a| a.info.id == id) else {
        return Opened::NotFound;
    };
    match agent.target {
        Target::Window { pid } if platform::focus_window_of(pid, &agent.info.title) => Opened::Yes,
        Target::Window { .. } => Opened::NotFound,
        Target::Link { url } if platform::open_link(&url) => Opened::Yes,
        Target::Link { .. } => Opened::NotFound,
        Target::Closed => Opened::Closed,
        Target::Nothing => Opened::MadeUp,
    }
}

#[tauri::command]
fn hide_widget(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let autostart = app.autolaunch();
    let result = if enabled {
        autostart.enable()
    } else {
        autostart.disable()
    };
    result.and_then(|()| autostart.is_enabled()).map_err(|e| e.to_string())
}

fn update_notifications(app: &AppHandle, alerts: &mut Alerts, agents: &[Agent]) {
    let settings = app.state::<Store>().settings();
    let changes = alerts.update(agents, &settings, now());
    for id in changes.over {
        platform::clear_notification(app, &id);
    }
    for alert in changes.new {
        let (handle, id) = (app.clone(), alert.id.clone());
        let clicked = move || {
            if !matches!(open_agent(handle.clone(), id.clone()), Opened::Yes) {
                show(&handle);
            }
        };
        if let Err(error) = platform::notify(app, &alert, settings.sound, clicked) {
            eprintln!("could not show a notification: {error}");
        }
    }
}

/// Sends the agents to the widget whenever something changed.
fn watch(app: AppHandle) {
    thread::spawn(move || {
        let mut last = None;
        let mut alerts = Alerts::default();
        loop {
            let agents = current_agents(&app);
            update_notifications(&app, &mut alerts, &agents);
            let agents = Some(agents);
            if agents != last {
                if let Err(error) = app.emit("agents", &agents) {
                    eprintln!("could not update the widget: {error}");
                }
                last = agents;
            }
            app.state::<Placement>().save();
            thread::sleep(REFRESH);
        }
    });
}

pub(crate) fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window::apply(&window);
    }
}

pub fn run() {
    let sample = SampleReader::new(now());
    let readers: Arc<Vec<Box<dyn Reader>>> = Arc::new(vec![
        Box::new(ClaudeReader::new()),
        Box::new(CodexReader::new()),
        Box::new(CopilotReader::new()),
        Box::new(sample.clone()),
    ]);

    tauri::Builder::default()
        // Starting whosonit again shows the widget that is already running.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Readers(readers))
        .invoke_handler(tauri::generate_handler![
            get_agents,
            dismiss_agent,
            get_settings,
            set_settings,
            shortcut_works,
            set_size,
            drag_ended,
            hide_widget,
            open_agent,
            get_autostart,
            set_autostart
        ])
        .on_window_event(|window, event| {
            let Some(widget) = window.app_handle().get_webview_window(window.label()) else {
                return;
            };
            let result = match event {
                WindowEvent::Moved(position) => window::moved(&widget, *position),
                WindowEvent::CloseRequested { api, .. } => {
                    // Alt+F4 hides the widget. Quit is in the tray menu.
                    api.prevent_close();
                    widget.hide()
                }
                _ => Ok(()),
            };
            if let Err(error) = result {
                eprintln!("window event failed: {error}");
            }
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            {
                // No icon in the Dock, and the widget stays when the user goes to another space.
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                if let Some(window) = app.get_webview_window("main") {
                    window.set_visible_on_all_workspaces(true)?;
                }
            }
            let folder = app.path().app_config_dir().ok();
            app.manage(Placement::load(folder.as_ref().map(|dir| dir.join("position.json"))));
            let store = Store::load(folder);
            let shortcut = store.settings().shortcut;
            app.manage(store);
            if let Some(Err(error)) = shortcut.map(|keys| register(app.handle(), &keys)) {
                eprintln!("could not register the shortcut: {error}");
            }
            tray::create(app.handle(), sample)?;
            watch(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("whosonit could not start")
        .run(|_app, _event| {
            // Opening the app again on a Mac does not start it twice, but tells the one that runs.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                show(_app);
            }
        });
}
