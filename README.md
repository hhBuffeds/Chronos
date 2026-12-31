# Chronos

A lightweight app usage tracker for Windows, written in Rust. Chronos runs in the system tray and records how long you spend in each app.

> **Early version (0.4.0).**

## Features

- Tracks the app you’re currently focused on
- Marks time as idle after 2 minutes without keyboard or mouse input
- Stops counting when the PC is locked or asleep
- Tray icon with “Start with Windows” and “Quit”
- Stats window: today, week, month, year, all time or custom dates
- Sort by time or name, and optionally exclude idle time
- Stores everything locally in SQLite. Nothing is sent anywhere.

## Usage

1. Run `chronos.exe`. A blue circle appears in the system tray (it may be under the `^` arrow).
2. Right-click it and tick **Start with Windows** if you want Chronos to launch at startup.
3. Right-click the icon and choose **Open stats** to see your time.

Your data is saved in `%LOCALAPPDATA%\Chronos\chronos.db`. You can open it with a tool such as [DB Browser for SQLite](https://sqlitebrowser.org).

To remove Chronos, untick **Start with Windows**, choose **Quit**, then delete the program and the data folder.

## Build from source

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
cargo build --release
```

The program is created at `target\release\chronos.exe`.

## Planned

- Open the window by left-clicking the tray icon
- PC on time, search, groups with colors
- Multi-monitor tracking and hiding apps
- A nicer interface