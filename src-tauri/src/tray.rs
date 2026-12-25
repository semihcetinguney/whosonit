//! The tray icon: show or hide the widget, pick made-up agents, quit.

use tauri::{
    image::Image,
    include_image,
    menu::{CheckMenuItem, MenuBuilder, MenuItem, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

use crate::{
    now,
    readers::sample::{SampleReader, Scene},
    window::Placement,
};

/// Windows shows tray icons at 16 pixels times the screen scale. These sizes are drawn to stay sharp.
fn icon(app: &AppHandle) -> Image<'static> {
    // The Mac menu bar scales it down itself.
    if cfg!(target_os = "macos") {
        return include_image!("icons/32x32.png");
    }
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    match (scale * 16.0).ceil() as u32 {
        0..=16 => include_image!("icons/tray-16.png"),
        17..=20 => include_image!("icons/tray-20.png"),
        21..=24 => include_image!("icons/tray-24.png"),
        _ => include_image!("icons/32x32.png"),
    }
}

pub fn toggle(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            crate::show(app);
        }
    }
}

pub fn create(app: &AppHandle, sample: SampleReader) -> tauri::Result<()> {
    let mut scenes = Vec::new();
    let mut submenu = SubmenuBuilder::new(app, "Made-up agents");
    for (scene, id, name) in Scene::ALL {
        let item = CheckMenuItem::with_id(app, id, name, true, scene == Scene::None, None::<&str>)?;
        submenu = submenu.item(&item);
        scenes.push((scene, id, item));
    }
    let menu = MenuBuilder::new(app)
        .item(&MenuItem::with_id(app, "toggle", "Show or hide", true, None::<&str>)?)
        .item(&submenu.build()?)
        .separator()
        .item(&MenuItem::with_id(app, "quit", "Quit whosonit", true, None::<&str>)?)
        .build()?;

    TrayIconBuilder::new()
        .icon(icon(app))
        .tooltip("whosonit")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "toggle" => toggle(app),
            "quit" => {
                app.state::<Placement>().save();
                app.exit(0);
            }
            id => {
                if let Some((scene, ..)) = scenes.iter().find(|(_, scene_id, _)| *scene_id == id) {
                    sample.set_scene(*scene, now());
                    for (other, _, item) in &scenes {
                        let _ = item.set_checked(other == scene);
                    }
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
