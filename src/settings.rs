//! The settings sidebar, and where the data is stored.
use auto_launch::{AutoLaunch, AutoLaunchBuilder};
use eframe::egui;
use rusqlite::Connection;
use std::{env, fs, path::PathBuf};

/// %LOCALAPPDATA%\Chronos. location.txt here remembers a chosen data folder.
fn default_folder() -> PathBuf {
    let folder = PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is not set"))
        .join("Chronos");
    fs::create_dir_all(&folder).expect("could not create the data folder");
    folder
}

pub fn database_path() -> PathBuf {
    fs::read_to_string(default_folder().join("location.txt"))
        .ok()
        .map(PathBuf::from)
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(default_folder)
        .join("chronos.db")
}

pub fn autostart() -> AutoLaunch {
    let exe = env::current_exe().expect("could not find the Chronos program");
    AutoLaunchBuilder::new()
        .set_app_name("Chronos")
        .set_app_path(&format!("\"{}\"", exe.display()))
        .build()
        .expect("could not set up startup")
}

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value INTEGER NOT NULL)",
        [],
    )?;
    Ok(())
}

pub fn get(db: &Connection, key: &str) -> i64 {
    db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| row.get(0))
        .unwrap_or(0)
}

fn set(db: &Connection, key: &str, value: i64) {
    let sql = "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)";
    if let Err(error) = db.execute(sql, rusqlite::params![key, value]) {
        eprintln!("Could not save the setting: {error}");
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Page { General, Themes }

pub struct Settings {
    pub open: bool,
    pub light: bool,
    /// The page shown on the right; None keeps the app list.
    pub page: Option<Page>,
    minimize: bool,
    confirm_delete: bool,
    message: String,
}

impl Settings {
    pub fn load(db: &Connection) -> Self {
        Settings {
            open: false,
            light: get(db, "light") != 0,
            page: None,
            minimize: get(db, "minimize_on_close") != 0,
            confirm_delete: false,
            message: String::new(),
        }
    }

    fn report(&mut self, success: &str, result: Result<(), Box<dyn std::error::Error>>) {
        self.message = match result {
            Ok(()) => success.into(),
            Err(error) => format!("That did not work: {error}"),
        };
    }

    /// Draws the sidebar. Returns true if the data was replaced or deleted.
    pub fn show(&mut self, ctx: &egui::Context, db: &mut Connection) -> bool {
        let mut changed = false;

        // "Close to minimize": the X button minimizes the window instead.
        if self.minimize && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }

        let open = self.open;
        egui::SidePanel::left("settings")
            .resizable(false)
            .exact_width(160.0)
            .show_animated(ctx, open, |ui| {
                if ui.button("← Back").clicked() {
                    self.open = false;
                    self.page = None;
                }
                ui.separator();
                ui.selectable_value(&mut self.page, Some(Page::General), "Settings");
                ui.selectable_value(&mut self.page, Some(Page::Themes), "Themes");
            });

        // Right side: the chosen page, in place of the app list.
        if self.page == Some(Page::General) {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Settings");

                ui.label("Language");
                egui::ComboBox::from_id_salt("language")
                    .selected_text("English")
                    .show_ui(ui, |ui| {
                        let _ = ui.selectable_label(true, "English");
                    });

                let mut startup = autostart().is_enabled().unwrap_or(false);
                if ui.checkbox(&mut startup, "Launch at startup").changed() {
                    let result = if startup { autostart().enable() } else { autostart().disable() };
                    if let Err(error) = result {
                        self.message = format!("Could not change startup: {error}");
                    }
                }
                if ui.checkbox(&mut self.minimize, "Close to minimize").changed() {
                    set(db, "minimize_on_close", self.minimize as i64);
                }

                ui.separator();
                ui.label("Data folder");
                let folder = database_path().parent().map(PathBuf::from).unwrap_or_default();
                ui.weak(folder.display().to_string());
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() {
                        let _ = std::process::Command::new("explorer").arg(&folder).spawn();
                    }
                    if ui.button("Change").clicked() {
                        if let Some(new) = rfd::FileDialog::new().pick_folder() {
                            match move_data(db, new) {
                                Ok(message) => {
                                    self.message = message;
                                    changed = true;
                                }
                                Err(error) => self.message = format!("Could not change: {error}"),
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Export CSV").clicked() {
                        let dialog = rfd::FileDialog::new()
                            .set_file_name("chronos.csv")
                            .add_filter("CSV", &["csv"]);
                        if let Some(file) = dialog.save_file() {
                            self.report("Exported.", crate::backup::export_csv(db, &file));
                        }
                    }
                    if ui.button("Back up").clicked() {
                        let dialog = rfd::FileDialog::new()
                            .set_file_name("chronos-backup.db")
                            .add_filter("Backup", &["db"]);
                        if let Some(file) = dialog.save_file() {
                            self.report("Backup saved.", crate::backup::back_up(db, &file));
                        }
                    }
                    if ui.button("Restore").clicked() {
                        let dialog = rfd::FileDialog::new().add_filter("Backup", &["db"]);
                        if let Some(file) = dialog.pick_file() {
                            let answer = rfd::MessageDialog::new()
                                .set_title("Restore backup?")
                                .set_description("This replaces all current data with the backup.")
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show();
                            if answer == rfd::MessageDialogResult::Yes {
                                self.report("Backup restored.", crate::backup::restore(db, &file));
                                changed = true;
                            }
                        }
                    }
                });
                if ui.button("Delete all data").clicked() {
                    self.confirm_delete = true;
                }
                ui.label(&self.message);
            });
        }
        if self.page == Some(Page::Themes) {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Themes");
                ui.horizontal(|ui| {
                    let dark = ui.radio_value(&mut self.light, false, "Dark");
                    let white = ui.radio_value(&mut self.light, true, "White");
                    if dark.changed() || white.changed() {
                        crate::look::set_light(ui.ctx(), self.light);
                        set(db, "light", self.light as i64);
                    }
                });
            });
        }

        if self.confirm_delete {
            egui::Window::new("Delete all data?")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("All recorded time, groups and app names will be erased.");
                    ui.label("This cannot be undone.");
                    ui.horizontal(|ui| {
                        if ui.button("Delete").clicked() {
                            self.message = match delete_all(db) {
                                Ok(()) => "All data deleted.".into(),
                                Err(error) => format!("Could not delete: {error}"),
                            };
                            self.confirm_delete = false;
                            changed = true;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_delete = false;
                        }
                    });
                });
        }
        changed
    }
}

fn delete_all(db: &Connection) -> rusqlite::Result<()> {
    // "reset" tells the tracker to start fresh.
    db.execute_batch(
        "BEGIN;
         DELETE FROM sessions; DELETE FROM background_sessions; DELETE FROM pc_sessions;
         DELETE FROM prefs; DELETE FROM paths; DELETE FROM app_groups;
         INSERT OR IGNORE INTO settings VALUES ('reset', 0);
         UPDATE settings SET value = value + 1 WHERE key = 'reset';
         COMMIT;
         VACUUM;",
    )
}

/// Copies the database to `folder`, unless one is already there, and switches to it.
fn move_data(db: &mut Connection, folder: PathBuf) -> Result<String, Box<dyn std::error::Error>> {
    let target = folder.join("chronos.db");
    let message = if target == database_path() {
        return Ok("That is already the data folder.".into());
    } else if target.exists() {
        "Now using the data already in that folder."
    } else {
        db.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
        "Data copied. The old file was kept."
    };
    let new = Connection::open(&target)?;
    init(&new)?;
    crate::groups::init(&new)?;
    fs::write(default_folder().join("location.txt"), folder.to_string_lossy().as_bytes())?;
    *db = new;
    Ok(message.into())
}
