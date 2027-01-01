# Chronos

A lightweight app usage tracker for Windows, written in Rust. Chronos runs in the system tray and records how long you spend in each app.

> **Version 1.0.0**

## Features

- Tracks focused time and background time for apps on the taskbar
- Right-click an app to rename it, hide it, open its file location or count it only when focused
- Search apps
- Clean interface with app icons and dark or white themes
- Settings for launch at startup, close to minimize, the data folder and deleting all data
- Create groups with their own colors, filter by group and hide a group from “All apps”
- Shows how long your PC has been on (Today and Custom views)
- Marks time as idle after 2 minutes without keyboard or mouse input
- Stops counting when the PC is locked or asleep
- Tray icon with “Start with Windows” and “Quit”
- Stats window: today, week, month, year, all time or custom dates
- Sort by most time, least time, name or recently used, and optionally exclude idle time
- Export to CSV, back up and restore your data
- Stores everything locally in SQLite. Nothing is sent anywhere.

## Install

1. Download `Chronos-Setup-1.0.0.exe` from the latest release and run it.
2. A golden clock appears in the system tray (it may be under the `^` arrow). Click it to see your time.

By default, your data is saved in `%LOCALAPPDATA%\Chronos\chronos.db`. You can change the folder in Settings.

To uninstall, quit Chronos from the tray, then remove it in **Windows Settings > Apps**. Your data is kept; delete the data folder to remove it too.

## Build from source

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
cargo build --release
```

The program is created at `target\release\chronos.exe`. To build the installer, compile `installer.iss` with [Inno Setup](https://jrsoftware.org/isdl.php).

## Credits

Chronos uses the [Inter](https://github.com/rsms/inter) font, licensed under the SIL Open Font License. See `assets/Inter-LICENSE.txt`.