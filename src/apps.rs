//! Which apps are focused or on the taskbar, and recording taskbar time.
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop, DESKTOP_SWITCHDESKTOP},
    UI::WindowsAndMessaging::*,
};

/// Where each app's program file is, filled in by `app_name`.
pub static PATHS: std::sync::Mutex<std::collections::BTreeMap<String, String>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

pub fn locked() -> bool {
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
        if desktop.is_null() {
            return true;
        }
        CloseDesktop(desktop);
    }
    crate::app_name(unsafe { GetForegroundWindow() }).as_deref() == Some("LockApp")
}

/// Called by Windows once per window.
unsafe extern "system" fn visit(window: HWND, data: LPARAM) -> i32 {
    let apps = &mut *(data as *mut HashSet<String>);
    let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);

    // Roughly the rules Windows uses to decide what gets a taskbar button.
    let on_taskbar = IsWindowVisible(window) != 0
        && window != GetShellWindow()
        && GetWindowTextLengthW(window) > 0
        && cloaked == 0
        && (style & WS_EX_APPWINDOW != 0
        || (style & WS_EX_TOOLWINDOW == 0 && GetWindow(window, GW_OWNER).is_null()));
    if on_taskbar {
        apps.extend(crate::app_name(window));
    }
    1
}

pub fn taskbar_apps() -> HashSet<String> {
    let mut apps = HashSet::new();
    unsafe { EnumWindows(Some(visit), &mut apps as *mut _ as LPARAM) };
    apps
}

pub struct Open {
    id: i64,
    idle: bool,
    start: i64,
    last_seen: i64,
    saved: i64,
}

pub fn record(
    db: &Connection,
    open: &mut HashMap<String, Open>,
    apps: &HashSet<String>,
    time: i64,
    idle: i64,
) -> rusqlite::Result<()> {
    let is_idle = idle >= crate::IDLE_LIMIT;
    let update = "UPDATE background_sessions SET end_time = MAX(start_time, ?1) WHERE id = ?2";
    let mut starts = HashMap::new();
    let names: Vec<String> = open.keys().cloned().collect();

    for name in names {
        let s = open.get_mut(&name).unwrap();
        let gap = time - s.last_seen > 5;
        if !gap && apps.contains(&name) && s.idle == is_idle {
            s.last_seen = time;
            if time - s.saved >= 10 {
                db.execute(update, params![time, s.id])?;
                s.saved = time;
            }
            continue;
        }
        let mut end = if gap { s.last_seen } else { time };
        if !gap && is_idle && !s.idle && apps.contains(&name) {
            end = (time - idle).max(s.start);
            starts.insert(name.clone(), end);
        }
        db.execute(update, params![end, s.id])?;
        open.remove(&name);
    }

    for name in apps {
        if !open.contains_key(name) {
            let start = starts.get(name).copied().unwrap_or(time);
            db.execute(
                "INSERT INTO background_sessions (app, start_time, end_time, idle) VALUES (?1, ?2, ?3, ?4)",
                params![name, start, time, is_idle],
            )?;
            let s = Open { id: db.last_insert_rowid(), idle: is_idle, start, last_seen: time, saved: time };
            open.insert(name.clone(), s);
            if let Some(path) = PATHS.lock().unwrap().get(name) {
                db.execute(
                    "INSERT OR REPLACE INTO paths (app, path) VALUES (?1, ?2)",
                    params![name, path],
                )?;
            }
        }
    }
    Ok(())
}