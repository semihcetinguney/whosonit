use std::{ffi::c_void, mem, process::Command, ptr};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tauri::WebviewWindow;

use super::Process;
use crate::geometry::Rect;

/// Apps that programs run in. Only used if the app is not a parent of the program, such as with tmux.
const TERMINALS: [&str; 8] = [
    "Terminal.app",
    "iTerm.app",
    "Ghostty.app",
    "Warp.app",
    "kitty.app",
    "WezTerm.app",
    "Alacritty.app",
    "Hyper.app",
];

/// Moves and resizes in one step. Doing it in two makes the widget jump.
pub fn set_bounds(window: &WebviewWindow, rect: Rect) -> tauri::Result<()> {
    let scale = window.scale_factor()?;
    let handle = window.clone();
    window.run_on_main_thread(move || {
        let (Some(main), Ok(pointer)) = (MainThreadMarker::new(), handle.ns_window()) else {
            return;
        };
        // The first screen has the menu bar. macOS measures from its bottom left corner, and up.
        let Some(screen) = NSScreen::screens(main).firstObject() else {
            return;
        };
        let logical = |v: i32| f64::from(v) / scale;
        let (width, height) = (logical(rect.width), logical(rect.height));
        let bottom = screen.frame().size.height - logical(rect.y) - height;
        let frame = NSRect::new(NSPoint::new(logical(rect.x), bottom), NSSize::new(width, height));
        // SAFETY: Tauri gives the window that `handle` keeps alive, and this is the main thread.
        let ns_window = unsafe { &*pointer.cast::<NSWindow>() };
        ns_window.setFrame_display(frame, true);
    })
}

struct Info {
    parent: u32,
    /// In milliseconds since 1970. None for processes of another user, such as `login`.
    started_at: Option<i64>,
}

/// The first fields of `proc_bsdshortinfo`, which is not in the libc crate. Also works for processes of other users.
#[repr(C)]
struct ShortInfo {
    pid: u32,
    parent: u32,
    other: [u32; 14],
}
const PROC_PIDT_SHORTBSDINFO: i32 = 13;

/// None if the process is not running.
fn info(pid: u32) -> Option<Info> {
    fn ask<T>(pid: u32, kind: i32) -> Option<T> {
        let size = mem::size_of::<T>() as i32;
        // SAFETY: only used with plain structs of numbers, for which zeros are fine. The size belongs to the buffer.
        unsafe {
            let mut found: T = mem::zeroed();
            let pointer = ptr::from_mut(&mut found).cast::<c_void>();
            (libc::proc_pidinfo(pid as i32, kind, 0, pointer, size) == size).then_some(found)
        }
    }
    if let Some(full) = ask::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) {
        return Some(Info {
            parent: full.pbi_ppid,
            started_at: Some((full.pbi_start_tvsec * 1000 + full.pbi_start_tvusec / 1000) as i64),
        });
    }
    ask::<ShortInfo>(pid, PROC_PIDT_SHORTBSDINFO).map(|short| Info {
        parent: short.parent,
        started_at: None,
    })
}

fn path(pid: u32) -> Option<String> {
    let mut text = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer and its size belong together.
    let length = unsafe { libc::proc_pidpath(pid as i32, text.as_mut_ptr().cast(), text.len() as u32) };
    text.truncate(usize::try_from(length).ok().filter(|l| *l > 0)?);
    String::from_utf8(text).ok()
}

/// The app that a program belongs to: the outermost one, because apps have helper apps inside them.
fn app_of(path: &str) -> Option<&str> {
    path.find(".app/").map(|end| &path[..end + ".app".len()])
}

fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn all_pids() -> Vec<u32> {
    // SAFETY: without a buffer, this returns how many there are. After that the buffer and its size belong together.
    unsafe {
        let count = libc::proc_listallpids(ptr::null_mut(), 0).max(0) as usize;
        // Some may start in the meantime.
        let mut pids = vec![0u32; count + 64];
        let size = (pids.len() * mem::size_of::<u32>()) as i32;
        let found = libc::proc_listallpids(pids.as_mut_ptr().cast(), size).max(0) as usize;
        pids.truncate(found);
        pids
    }
}

/// Whether the process is running. One that started after `known_at` is a later process that got the same number.
pub fn is_running(pid: u32, _started: Option<u64>, known_at: i64) -> bool {
    /// The clock can be set a little between the two.
    const MARGIN_MS: i64 = 5_000;
    info(pid).is_some_and(|i| i.started_at.is_none_or(|at| at <= known_at + MARGIN_MS))
}

/// All running programs with this file name. An app is named after its folder, such as "ChatGPT.app",
/// because the program inside can have the same name as a command.
pub fn processes_named(name: &str) -> Option<Vec<Process>> {
    let pids = all_pids();
    if pids.is_empty() {
        return None;
    }
    let found = pids.into_iter().filter_map(|pid| {
        path(pid).filter(|p| last_part(p) == name)?;
        let info = info(pid)?;
        // Without a living parent, a process belongs to launchd, number 1.
        let parent = Some(info.parent).filter(|p| *p > 1).and_then(path);
        Some(Process {
            pid,
            started_at: info.started_at.unwrap_or(0),
            parent: parent.map(|p| last_part(app_of(&p).unwrap_or(&p)).to_string()),
        })
    });
    Some(found.collect())
}

/// `open` starts nothing new if the app already runs. It also brings back minimized windows.
fn open(what: &str) -> bool {
    Command::new("/usr/bin/open")
        .arg(what)
        .status()
        .is_ok_and(|s| s.success())
}

/// Opens a link in the app that is registered for it.
pub fn open_link(url: &str) -> bool {
    open(url)
}

/// Brings the app that a process runs in to the front. macOS does not let us pick one of its windows.
pub fn focus_window_of(pid: u32, _title: &str) -> bool {
    if info(pid).is_none() {
        return false;
    }
    parent_app(pid).or_else(terminal_app).is_some_and(|app| open(&app))
}

/// Starts at the parent, because Claude Code itself can be packed as an app without windows.
fn parent_app(pid: u32) -> Option<String> {
    let mut current = pid;
    // The limit is only there in case the numbers form a circle.
    for _ in 0..32 {
        current = info(current)?.parent;
        if current <= 1 {
            return None;
        }
        if let Some(app) = path(current).as_deref().and_then(app_of) {
            return Some(app.to_string());
        }
    }
    None
}

fn terminal_app() -> Option<String> {
    let paths: Vec<String> = all_pids().into_iter().filter_map(path).collect();
    let apps: Vec<&str> = paths.iter().filter_map(|p| app_of(p)).collect();
    TERMINALS
        .iter()
        .find_map(|name| apps.iter().find(|app| last_part(app) == *name))
        .map(|app| (*app).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_running_processes() {
        let own = std::process::id();
        let now = crate::now();
        assert!(is_running(own, None, now));
        assert!(!is_running(own, None, now - 3_600_000));
        assert!(!is_running(99_999_999, None, now));

        let file = path(own).unwrap();
        let found = processes_named(last_part(&file)).unwrap();
        let found = found.iter().find(|p| p.pid == own).unwrap();
        assert!((now - 600_000..=now).contains(&found.started_at));
        assert!(found.parent.is_some());
        assert!(processes_named("no-such-program").unwrap().is_empty());
        // Of another user.
        assert!(info(1).is_some());
    }

    #[test]
    fn finds_the_outermost_app() {
        let helper = "/Applications/Shop Code.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper";
        assert_eq!(app_of(helper), Some("/Applications/Shop Code.app"));
        assert_eq!(app_of("/usr/bin/login"), None);
    }
}
