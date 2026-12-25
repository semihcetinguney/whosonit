//! Keeps the widget the size of its content, on screen, and where the user left it.

use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use tauri::{Manager, PhysicalPosition, WebviewWindow};

use crate::{
    geometry::{Anchor, Rect, Side},
    platform,
};

/// Transparent space around the widget for its shadow. Keep it in step with style.css.
const MARGIN: f64 = 12.0;

#[derive(Default)]
struct State {
    anchor: Option<Anchor>,
    /// Size of the widget itself, in logical pixels.
    size: Option<(f64, f64)>,
    /// Where we last put the window, to tell our own moves from the user's.
    placed: Option<(i32, i32)>,
    unsaved: bool,
}

pub struct Placement {
    file: Option<PathBuf>,
    state: Mutex<State>,
}

impl Placement {
    pub fn load(file: Option<PathBuf>) -> Self {
        let anchor = file
            .as_ref()
            .and_then(|f| fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok());
        Self {
            file,
            state: Mutex::new(State {
                anchor,
                ..State::default()
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Saves the position if the user moved the widget since the last call.
    pub fn save(&self) {
        let anchor = {
            let mut state = self.lock();
            if !std::mem::take(&mut state.unsaved) {
                return;
            }
            state.anchor
        };
        let (Some(anchor), Some(file)) = (anchor, &self.file) else {
            return;
        };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(file, serde_json::to_vec(&anchor)?)
        };
        if let Err(error) = write() {
            eprintln!("could not save the position: {error}");
        }
    }
}

/// The usable part (without the taskbar) of the screen nearest to a point, and its scale.
fn screen_near(window: &WebviewWindow, x: i32, y: i32) -> tauri::Result<Option<(Rect, f64)>> {
    Ok(window
        .available_monitors()?
        .iter()
        .map(|m| {
            let a = m.work_area();
            let area = Rect {
                x: a.position.x,
                y: a.position.y,
                width: a.size.width as i32,
                height: a.size.height as i32,
            };
            (area, m.scale_factor())
        })
        .min_by_key(|(area, _)| area.distance(x, y)))
}

fn primary_corner(window: &WebviewWindow) -> tauri::Result<Anchor> {
    let monitor = window.primary_monitor()?;
    let (x, y) = monitor.map_or((0, 0), |m| (m.position().x, m.position().y));
    let area = screen_near(window, x + 1, y + 1)?.map(|(area, _)| area);
    Ok(area.map_or(Anchor { x, y, side: Side::Left }, Anchor::top_right))
}

/// Puts the window at its anchor, with the size of its content.
pub fn apply(window: &WebviewWindow) -> tauri::Result<Side> {
    let placement = window.state::<Placement>();
    let (anchor, size) = {
        let state = placement.lock();
        (state.anchor, state.size)
    };
    let anchor = match anchor {
        Some(anchor) => anchor,
        None => primary_corner(window)?,
    };
    // One pixel inwards, so that a corner on the border between two screens picks the right one.
    let inside = if anchor.side == Side::Right {
        anchor.x - 1
    } else {
        anchor.x + 1
    };
    if let (Some((width, height)), Some((area, scale))) = (size, screen_near(window, inside, anchor.y + 1)?) {
        let physical = |v: f64| ((v + 2.0 * MARGIN) * scale).ceil() as i32;
        let rect = anchor.place(physical(width), physical(height), area);
        {
            let mut state = placement.lock();
            state.anchor = Some(anchor);
            state.placed = Some((rect.x, rect.y));
        }
        platform::set_bounds(window, rect)?;
    }
    Ok(anchor.side)
}

pub fn set_size(window: &WebviewWindow, width: f64, height: f64) -> tauri::Result<Side> {
    let first = window
        .state::<Placement>()
        .lock()
        .size
        .replace((width, height))
        .is_none();
    let side = apply(window)?;
    if first {
        window.show()?;
    }
    Ok(side)
}

/// Remembers a position the user dragged the widget to.
pub fn moved(window: &WebviewWindow, position: PhysicalPosition<i32>) -> tauri::Result<()> {
    let placement = window.state::<Placement>();
    {
        let state = placement.lock();
        if state.size.is_none() || state.placed == Some((position.x, position.y)) {
            return Ok(());
        }
    }
    let size = window.outer_size()?;
    let rect = Rect {
        x: position.x,
        y: position.y,
        width: size.width as i32,
        height: size.height as i32,
    };
    if let Some((area, _)) = screen_near(window, rect.x + rect.width / 2, rect.y + rect.height / 2)? {
        let mut state = placement.lock();
        state.anchor = Some(Anchor::of(rect, area));
        state.unsaved = true;
    }
    Ok(())
}
