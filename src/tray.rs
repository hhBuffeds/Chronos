use auto_launch::AutoLaunchBuilder;
use std::{
    env, fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};
use tray_icon::{
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem},
    Icon, TrayIconBuilder,
};
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, TranslateMessage, MSG},
};

/// True if another copy of Chronos is running (it would count time twice).
fn already_running() -> bool {
    let name: Vec<u16> = "ChronosTracker\0".encode_utf16().collect();
    unsafe {
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

/// %LOCALAPPDATA%\Chronos\chronos.db
pub fn database_path() -> PathBuf {
    let folder = PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is not set"))
        .join("Chronos");
    fs::create_dir_all(&folder).expect("could not create the data folder");
    folder.join("chronos.db")
}

/// A simple blue circle, so no image file is needed.
fn icon() -> Icon {
    let mut pixels = Vec::new();
    for y in 0..32i32 {
        for x in 0..32i32 {
            let inside = (x - 16).pow(2) + (y - 16).pow(2) <= 15 * 15;
            pixels.extend_from_slice(&[60, 130, 246, if inside { 255 } else { 0 }]);
        }
    }
    Icon::from_rgba(pixels, 32, 32).expect("invalid icon")
}

pub fn run() {
    if already_running() {
        return;
    }

    let exe = env::current_exe().expect("could not find the Chronos program");
    let autostart = AutoLaunchBuilder::new()
        .set_app_name("Chronos")
        .set_app_path(&format!("\"{}\"", exe.display()))
        .build()
        .expect("could not set up startup");

    let startup = CheckMenuItem::new(
        "Start with Windows",
        true,
        autostart.is_enabled().unwrap_or(false),
        None,
    );
    let open = MenuItem::new("Open stats", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &startup, &quit])
        .expect("could not build the menu");

    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Chronos")
        .with_icon(icon())
        .build()
        .expect("could not create the tray icon");

    let running = Arc::new(AtomicBool::new(true));
    let flag = running.clone();
    let tracker = thread::spawn(move || {
        if let Err(error) = crate::track(&database_path(), &flag) {
            eprintln!("Tracking stopped: {error}");
            std::process::exit(1);
        }
    });

    // Windows needs this message loop for the tray icon to respond.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == *open.id() {
                if let Err(error) = std::process::Command::new(&exe).arg("--stats").spawn() {
                    eprintln!("Could not open stats: {error}");
                }
            }
            if event.id == *quit.id() {
                running.store(false, Ordering::Relaxed);
                let _ = tracker.join();
                return;
            }
            if event.id == *startup.id() {
                let result = if startup.is_checked() {
                    autostart.enable()
                } else {
                    autostart.disable()
                };
                if result.is_err() {
                    startup.set_checked(!startup.is_checked());
                }
            }
        }
    }
}
