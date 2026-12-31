# Chronos

A lightweight app usage tracker for Windows, written in Rust. Chronos runs in the system tray and records how long you spend in each app.

> **Early version (0.1.0).** Chronos records your time, but there is no stats window yet.

## Features

- Tracks the app you’re currently focused on
- Marks time as idle after 2 minutes without keyboard or mouse input
- Stops counting when the PC is locked or asleep
- Tray icon with “Start with Windows” and “Quit”
- Stores everything locally in SQLite. Nothing is sent anywhere.

## Usage

1. Run `chronos.exe`. A blue circle appears in the system tray (it may be under the `^` arrow).
2. Right-click it and tick **Start with Windows** if you want Chronos to launch at startup.

Your data is saved in `%LOCALAPPDATA%\Chronos\chronos.db`. You can open it with a tool such as [DB Browser for SQLite](https://sqlitebrowser.org).

To remove Chronos, untick **Start with Windows**, choose **Quit**, then delete the program and the data folder.

## Build from source

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
cargo build --release
```

The program is created at `target\release\chronos.exe`.

## Planned

- Stats window with daily, weekly, monthly, yearly and custom views
- Sorting
- Option to exclude idle time