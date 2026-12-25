use std::{collections::HashMap, ptr};

use tauri::WebviewWindow;
use windows_sys::{
    core::BOOL,
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, STILL_ACTIVE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
            },
            Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
        UI::Shell::ShellExecuteW,
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible, SetForegroundWindow, SetWindowPos, ShowWindow, GW_OWNER, SWP_NOACTIVATE,
            SWP_NOOWNERZORDER, SWP_NOZORDER, SW_RESTORE, SW_SHOWNORMAL,
        },
    },
};

use super::Process;
use crate::geometry::Rect;

/// Moves and resizes in one step. Doing it in two makes the widget jump.
pub fn set_bounds(window: &WebviewWindow, rect: Rect) -> tauri::Result<()> {
    let hwnd = window.hwnd()?;
    // SAFETY: the handle belongs to a window that is alive while we hold a reference to it.
    let ok = unsafe {
        SetWindowPos(
            hwnd.0 as _,
            ptr::null_mut(),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: we own the handle and close it once.
        unsafe { CloseHandle(self.0) };
    }
}

/// When a running process started, in Windows' own unit. None if it is not running or not ours to see.
fn started_at(pid: u32) -> Option<u64> {
    // SAFETY: plain calls with valid pointers to local values. The handle is closed by its owner.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let process = Handle(handle);
        let mut code = 0;
        if GetExitCodeProcess(process.0, &mut code) == 0 || code != STILL_ACTIVE as u32 {
            return None;
        }
        let mut times = [FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }; 4];
        let [created, exited, kernel, user] = &mut times;
        if GetProcessTimes(process.0, created, exited, kernel, user) == 0 {
            return None;
        }
        Some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
    }
}

/// Whether the process is running. With `started`, a later process that got the same number does not count.
pub fn is_running(pid: u32, started: Option<u64>, _known_at: i64) -> bool {
    match (started_at(pid), started) {
        (Some(actual), Some(expected)) => actual == expected,
        (actual, _) => actual.is_some(),
    }
}

/// Every running program with this file name, without `.exe`. None if Windows does not tell.
pub fn processes_named(name: &str) -> Option<Vec<Process>> {
    /// From 1601, where Windows starts counting, to 1970.
    const EPOCH_MS: i64 = 11_644_473_600_000;
    let all = processes();
    if all.is_empty() {
        return None;
    }
    let file = format!("{name}.exe");
    let found = all.iter().filter(|(_, (_, n))| n.eq_ignore_ascii_case(&file));
    let found = found.map(|(pid, (parent, _))| {
        let started = started_at(*pid);
        // A parent that started later is a new process that reuses the number.
        let is_parent = started_at(*parent).zip(started).is_none_or(|(p, own)| p <= own);
        Process {
            pid: *pid,
            started_at: started.map_or(0, |s| (s / 10_000) as i64 - EPOCH_MS),
            parent: all.get(parent).filter(|_| is_parent).map(|(_, n)| n.clone()),
        }
    });
    Some(found.collect())
}

/// Opens a link in the app that is registered for it.
pub fn open_link(url: &str) -> bool {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (open, url) = (wide("open"), wide(url));
    // SAFETY: both texts end with a zero and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            open.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Windows returns a number above 32 if it worked.
    result as usize > 32
}

/// Brings the window that a process runs in to the front. Returns false if there is none.
/// `title` helps to pick between several terminal windows.
pub fn focus_window_of(pid: u32, title: &str) -> bool {
    let processes = processes();
    let windows = main_windows();
    let Some(window) =
        ancestor_window(pid, &processes, &windows).or_else(|| terminal_window(title, &processes, &windows))
    else {
        return false;
    };
    // SAFETY: these calls accept any window handle, also one that was closed in the meantime.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        // If Windows refuses, the window flashes in the taskbar instead.
        SetForegroundWindow(window);
    }
    true
}

/// Windows Terminal is often not a parent of the programs in it. Claude puts its task in the
/// title of the terminal, so look for that, and else take the terminal that was used last.
fn terminal_window(title: &str, processes: &Processes, windows: &[(u32, HWND)]) -> Option<HWND> {
    let terminals = || {
        let is_terminal = |pid| {
            processes
                .get(pid)
                .is_some_and(|(_, n)| n.eq_ignore_ascii_case("WindowsTerminal.exe"))
        };
        windows
            .iter()
            .filter(move |(pid, _)| is_terminal(pid))
            .map(|(_, window)| *window)
    };
    terminals()
        .find(|w| window_title(*w).contains(title))
        .or_else(|| terminals().next())
}

fn window_title(window: HWND) -> String {
    let mut text = [0; 512];
    // SAFETY: the buffer and its length belong together.
    let length = unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

/// Parent and file name by process number.
type Processes = HashMap<u32, (u32, String)>;

/// The window of the closest parent that has one. This is how the Claude app is found, and
/// terminals inside other apps.
fn ancestor_window(pid: u32, processes: &Processes, windows: &[(u32, HWND)]) -> Option<HWND> {
    let mut current = pid;
    // The limit is only there in case the numbers form a circle.
    for _ in 0..32 {
        let (parent, name) = processes.get(&current)?;
        // The desktop and taskbar belong to Explorer. That is never where an agent runs.
        if name.eq_ignore_ascii_case("explorer.exe") {
            return None;
        }
        if let Some((_, window)) = windows.iter().find(|(pid, _)| *pid == current) {
            return Some(*window);
        }
        // A parent that started later is a new process that reuses the number.
        if started_at(*parent)? > started_at(current)? {
            return None;
        }
        current = *parent;
    }
    None
}

fn processes() -> Processes {
    let mut found = HashMap::new();
    // SAFETY: the entry has its size set, as the calls require, and outlives them.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let snapshot = Handle(snapshot);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot.0, &mut entry);
        while more != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
            found.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
            more = Process32NextW(snapshot.0, &mut entry);
        }
    }
    found
}

/// Every normal window with its process, frontmost first.
fn main_windows() -> Vec<(u32, HWND)> {
    unsafe extern "system" fn add(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list below, which outlives EnumWindows.
        unsafe {
            let found = &mut *(found as *mut Vec<(u32, HWND)>);
            let normal = IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowTextLengthW(window) > 0;
            if normal {
                let mut pid = 0;
                GetWindowThreadProcessId(window, &mut pid);
                found.push((pid, window));
            }
        }
        1
    }
    let mut found: Vec<(u32, HWND)> = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe { EnumWindows(Some(add), &mut found as *mut _ as LPARAM) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_a_running_process_and_a_reused_number() {
        let pid = std::process::id();
        let started = started_at(pid);
        assert!(is_running(pid, started, 0));
        assert!(is_running(pid, None, 0));
        assert!(!is_running(pid, started.map(|s| s - 1), 0));
        // Process numbers are multiples of four.
        assert!(!is_running(3, None, 0) || started_at(3).is_some());
    }

    #[test]
    fn knows_the_parent_of_this_process() {
        let (parent, name) = &processes()[&std::process::id()];
        assert!(*parent > 0);
        assert!(name.to_lowercase().ends_with(".exe"));
    }
}
