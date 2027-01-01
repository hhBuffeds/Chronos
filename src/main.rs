// No terminal window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod backup;
mod groups;
mod look;
mod settings;
mod stats;
mod tray;

use rusqlite::{params, Connection};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::SystemInformation::GetTickCount,
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

/// Mark time as idle after this long without keyboard or mouse input.
const IDLE_LIMIT: i64 = 2 * 60;

/// Seconds since the last keyboard or mouse input.
fn idle_seconds() -> i64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return 0;
        }
        (GetTickCount().wrapping_sub(info.dwTime) / 1000) as i64
    }
}

/// Returns the executable name of a window, e.g. "Discord".
pub fn app_name(window: windows_sys::Win32::Foundation::HWND) -> Option<String> {
    unsafe {
        if window.is_null() {
            return None;
        }

        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);

        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }

        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &mut length,
        );
        CloseHandle(process);

        if ok == 0 {
            return None;
        }

        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        let name = Path::new(&path).file_stem()?.to_string_lossy().into_owned();
        apps::PATHS.lock().unwrap().insert(name.clone(), path);
        Some(name)
    }
}

struct Session {
    id: i64,
    app: String,
    idle: bool,
    start: i64,
    last_seen: i64,
    last_saved: i64,
}

/// Current time in seconds since 1970.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is before 1970")
        .as_secs() as i64
}

fn save_end(db: &Connection, id: i64, end: i64) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE sessions SET end_time = MAX(start_time, ?1) WHERE id = ?2",
        params![end, id],
    )?;
    Ok(())
}

fn print_today(db: &Connection) -> rusqlite::Result<()> {
    let mut query = db.prepare(
        "SELECT app, SUM(end_time - start_time) AS total FROM sessions
         WHERE start_time >= CAST(strftime('%s', 'now', 'localtime', 'start of day', 'utc') AS INTEGER)
         GROUP BY app ORDER BY total DESC",
    )?;
    let rows = query.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;

    println!("\n--- Today ---");
    for row in rows {
        let (app, secs) = row?;
        println!(
            "{app}: {}h {}m {}s",
            secs / 3600,
            secs % 3600 / 60,
            secs % 60
        );
    }
    Ok(())
}

/// Records sessions until `running` becomes false.
fn track(database: &Path, running: &AtomicBool) -> rusqlite::Result<()> {
    let db = Connection::open(database)?;
    db.execute(
        "CREATE TABLE IF NOT EXISTS sessions (
            id         INTEGER PRIMARY KEY,
            app        TEXT    NOT NULL,
            start_time INTEGER NOT NULL,
            end_time   INTEGER NOT NULL
        )",
        [],
    )?;
    // Add the idle column to older databases. This fails harmlessly if it exists.
    let _ = db.execute(
        "ALTER TABLE sessions ADD COLUMN idle INTEGER NOT NULL DEFAULT 0",
        [],
    );

    db.pragma_update(None, "journal_mode", "WAL")?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS background_sessions (
            id INTEGER PRIMARY KEY, app TEXT NOT NULL,
            start_time INTEGER NOT NULL, end_time INTEGER NOT NULL,
            idle INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS prefs (
            app TEXT PRIMARY KEY,
            focus_only INTEGER NOT NULL DEFAULT 0,
            hidden INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS pc_sessions (
            id INTEGER PRIMARY KEY, start_time INTEGER NOT NULL, end_time INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS paths (app TEXT PRIMARY KEY, path TEXT NOT NULL);",
    )?;
    // Fails harmlessly if the column already exists.
    let _ = db.execute("ALTER TABLE prefs ADD COLUMN name TEXT", []);
    let mut open = std::collections::HashMap::new();
    let mut current: Option<Session> = None;
    settings::init(&db)?;
    let reset = settings::get(&db, "reset");
    // (row id, last check, last save)
    let mut pc: Option<(i64, i64, i64)> = None;

    while running.load(Ordering::Relaxed) {
        // Start over if the data folder changed or the data was deleted.
        if settings::database_path() != database || settings::get(&db, "reset") != reset {
            return Ok(());
        }
        let time = now();
        let idle = idle_seconds();
        let is_idle = idle >= IDLE_LIMIT;

        // PC on time: a gap means it was asleep or off, so start a new row.
        match &mut pc {
            Some((id, last, saved)) if time - *last <= 5 => {
                *last = time;
                if time - *saved >= 10 {
                    db.execute(
                        "UPDATE pc_sessions SET end_time = ?1 WHERE id = ?2",
                        params![time, *id],
                    )?;
                    *saved = time;
                }
            }
            _ => {
                db.execute(
                    "INSERT INTO pc_sessions (start_time, end_time) VALUES (?1, ?1)",
                    params![time],
                )?;
                pc = Some((db.last_insert_rowid(), time, time));
            }
        }
        // LockApp is the Windows lock screen.
        let app = app_name(unsafe { GetForegroundWindow() }).filter(|_| !apps::locked());
        let mut background = if apps::locked() { Default::default() } else { apps::taskbar_apps() };
        // The focused app is already counted as focused time.
        if let Some(name) = &app {
            background.remove(name);
        }
        // Apps set to "Count only when focused" gain no background time.
        let mut query = db.prepare_cached("SELECT app FROM prefs WHERE focus_only = 1")?;
        for name in query.query_map([], |row| row.get::<_, String>(0))? {
            background.remove(&name?);
        }
        drop(query);
        apps::record(&db, &mut open, &background, time, idle)?;

        // A long gap between checks means the PC was asleep.
        let continues = current.as_ref().is_some_and(|s| {
            app.as_deref() == Some(s.app.as_str())
                && s.idle == is_idle
                && time - s.last_seen <= 5
        });

        if continues {
            if let Some(s) = current.as_mut() {
                s.last_seen = time;
                if time - s.last_saved >= 10 {
                    save_end(&db, s.id, time)?;
                    s.last_saved = time;
                }
            }
        } else {
            let mut start = time;
            if let Some(s) = current.take() {
                let mut end = if time - s.last_seen <= 5 { time } else { s.last_seen };
                // Just became idle in the same app: the idle time began
                // at the last input, so split the session there.
                if is_idle && !s.idle && end == time && app.as_deref() == Some(s.app.as_str()) {
                    end = (time - idle).max(s.start);
                    start = end;
                }
                save_end(&db, s.id, end)?;
                print_today(&db)?;
            }
            if let Some(app) = app {
                db.execute(
                    "INSERT INTO sessions (app, start_time, end_time, idle) VALUES (?1, ?2, ?3, ?4)",
                    params![app, start, time, is_idle],
                )?;
                current = Some(Session {
                    id: db.last_insert_rowid(),
                    app,
                    idle: is_idle,
                    start,
                    last_seen: time,
                    last_saved: time,
                });
            }
        }

        thread::sleep(Duration::from_secs(1));
    }

    // Save the last session before quitting.
    if let Some(s) = current {
        save_end(&db, s.id, now())?;
    }
    Ok(())
}

fn main() {
    // The window runs as its own process, so the tracker stays small.
    if std::env::args().any(|arg| arg == "--stats") {
        stats::run();
    } else {
        tray::run();
    }
}
