use crate::groups::{self, Group};
use eframe::egui;
use rusqlite::{params, Connection};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Period { Today, Week, Month, Year, All, Custom }

struct Stats {
    db: Connection,
    period: Period,
    from: String,
    to: String,
    exclude_idle: bool,
    sort_by_name: bool,
    search: String,
    /// The app being renamed and the text typed so far.
    renaming: Option<(String, String)>,
    /// Selected group filter; None shows every app.
    group: Option<i64>,
    editor: Option<groups::Editor>,
}

struct Row {
    app: String,
    label: String,
    path: Option<String>,
    group: Option<i64>,
    focused: i64,
    background: i64,
    focus_only: bool,
    hidden: bool,
}

impl Row {
    fn counted(&self) -> i64 {
        self.focused + self.background
    }
}

impl Stats {
    /// First and last day (inclusive) of the selected period.
    fn days(&self) -> rusqlite::Result<(String, String)> {
        let first = match self.period {
            Period::Today => "date('now','localtime')",
            Period::Week => "date('now','localtime','weekday 0','-6 days')",
            Period::Month => "date('now','localtime','start of month')",
            Period::Year => "date('now','localtime','start of year')",
            Period::All => "'1970-01-02'",
            Period::Custom => return Ok((self.from.clone(), self.to.clone())),
        };
        self.db.query_row(
            &format!("SELECT {first}, date('now','localtime')"),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    }

    /// Sessions crossing the start or end of the period are cut there.
    fn rows(&self) -> rusqlite::Result<Vec<Row>> {
        let (first, last) = self.days()?;
        let sql = "WITH range AS (SELECT
                CAST(strftime('%s', ?1, 'utc') AS INTEGER) AS lo,
                CAST(strftime('%s', ?2, '+1 day', 'utc') AS INTEGER) AS hi),
             times AS (
                SELECT app, start_time, end_time, idle, 1 AS f FROM sessions
                UNION ALL
                SELECT app, start_time, end_time, idle, 0 FROM background_sessions),
             sums AS (
                SELECT app,
                    SUM(f * (MIN(end_time, hi) - MAX(start_time, lo))) AS focused,
                    SUM((1 - f) * (MIN(end_time, hi) - MAX(start_time, lo))) AS background
                FROM times, range
                WHERE end_time > lo AND start_time < hi AND (idle = 0 OR ?3 = 0)
                GROUP BY app)
             SELECT app, focused, background, IFNULL(focus_only, 0), IFNULL(hidden, 0),
                    IFNULL(name, app), path, group_id
             FROM sums LEFT JOIN prefs USING (app) LEFT JOIN paths USING (app)";
        let mut query = self.db.prepare(sql)?;
        let rows = query.query_map(params![first, last, self.exclude_idle], |r| {
            Ok(Row {
                app: r.get(0)?,
                focused: r.get(1)?,
                background: r.get(2)?,
                focus_only: r.get(3)?,
                hidden: r.get(4)?,
                label: r.get(5)?,
                path: r.get(6)?,
                group: r.get(7)?,
            })
        })?;
        let mut rows: Vec<Row> = rows.collect::<rusqlite::Result<_>>()?;
        if self.sort_by_name {
            rows.sort_by_key(|r| r.label.to_lowercase());
        } else {
            rows.sort_by_key(|r| std::cmp::Reverse(r.counted()));
        }
        Ok(rows)
    }

    /// How long the PC was on and awake during the period.
    fn pc_time(&self) -> rusqlite::Result<i64> {
        let (first, last) = self.days()?;
        self.db.query_row(
            "WITH range AS (SELECT
                CAST(strftime('%s', ?1, 'utc') AS INTEGER) AS lo,
                CAST(strftime('%s', ?2, '+1 day', 'utc') AS INTEGER) AS hi)
             SELECT IFNULL(SUM(MIN(end_time, hi) - MAX(start_time, lo)), 0)
             FROM pc_sessions, range WHERE end_time > lo AND start_time < hi",
            params![first, last],
            |row| row.get(0),
        )
    }

    fn set_pref(&self, app: &str, column: &str, value: bool) {
        let sql = format!(
            "INSERT INTO prefs (app, {column}) VALUES (?1, ?2)
             ON CONFLICT(app) DO UPDATE SET {column} = ?2"
        );
        if let Err(error) = self.db.execute(&sql, params![app, value]) {
            eprintln!("Could not save the setting: {error}");
        }
    }

    /// Returns the row the person asked to rename.
    fn list(&self, ui: &mut egui::Ui, rows: &[Row], groups: &[Group]) -> Option<(String, String)> {
        let mut rename = None;
        let shown: Vec<&Row> = rows
            .iter()
            .filter(|r| {
                let in_view = match self.group {
                    Some(id) => r.group == Some(id),
                    // "All apps" leaves out apps in excluded groups.
                    None => !groups.iter().any(|g| g.excluded && r.group == Some(g.id)),
                };
                !r.hidden && in_view
            })
            .collect();
        let focused: i64 = shown.iter().copied().map(|r| r.focused).sum();
        let longest = shown.iter().copied().map(Row::counted).max().unwrap_or(1).max(1);
        let search = self.search.to_lowercase();

        ui.heading(format!("Time in focus: {}", duration(focused)));
        egui::ScrollArea::vertical().show(ui, |ui| {
            for r in shown.iter().copied().filter(|r| r.label.to_lowercase().contains(&search)) {
                let mode = if r.focus_only { "  (focus only)" } else { "" };
                let text = format!("{}  •  {}{mode}", r.label, duration(r.counted()));
                let label = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
                let mut progress = egui::ProgressBar::new(r.counted() as f32 / longest as f32);
                if let Some(group) = groups.iter().find(|g| Some(g.id) == r.group) {
                    progress = progress.fill(group.color32());
                }
                let bar = ui.add(progress);
                let response = label.union(bar.interact(egui::Sense::click()));
                response
                    .on_hover_text(format!(
                        "Focused: {}\nBackground: {}\n{}",
                        duration(r.focused),
                        duration(r.background),
                        r.path.as_deref().unwrap_or("Location not recorded yet")
                    ))
                    .context_menu(|ui| {
                        if ui.button("Rename").clicked() {
                            rename = Some((r.app.clone(), r.label.clone()));
                            ui.close();
                        }
                        if let Some(path) = &r.path {
                            if ui.button("Open file location").clicked() {
                                open_location(path);
                                ui.close();
                            }
                        }
                        ui.menu_button("Group", |ui| {
                            if ui.radio(r.group.is_none(), "No group").clicked() {
                                groups::assign(&self.db, &r.app, None);
                                ui.close();
                            }
                            for g in groups {
                                if ui.radio(r.group == Some(g.id), &g.name).clicked() {
                                    groups::assign(&self.db, &r.app, Some(g.id));
                                    ui.close();
                                }
                            }
                        });
                        let mut only = r.focus_only;
                        if ui.checkbox(&mut only, "Count only when focused").changed() {
                            self.set_pref(&r.app, "focus_only", only);
                            ui.close();
                        }
                        if ui.button("Don't count this app").clicked() {
                            self.set_pref(&r.app, "hidden", true);
                            ui.close();
                        }
                    });
            }
            ui.collapsing("Hidden apps", |ui| {
                for r in rows.iter().filter(|r| r.hidden) {
                    if ui.button(format!("Restore {}", r.label)).clicked() {
                        self.set_pref(&r.app, "hidden", false);
                    }
                }
            });
        });
        rename
    }

    fn rename_window(&mut self, ctx: &egui::Context) {
        let Some((app, text)) = &mut self.renaming else { return };
        let (mut save, mut cancel) = (false, false);
        egui::Window::new("Rename")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.text_edit_singleline(text);
                ui.label("Leave empty to restore the original name.");
                ui.horizontal(|ui| {
                    save = ui.button("Save").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if save {
            let sql = "INSERT INTO prefs (app, name) VALUES (?1, NULLIF(?2, ''))
                       ON CONFLICT(app) DO UPDATE SET name = NULLIF(?2, '')";
            if let Err(error) = self.db.execute(sql, params![app.as_str(), text.trim()]) {
                eprintln!("Could not rename: {error}");
            }
        }
        if save || cancel {
            self.renaming = None;
        }
    }
}

/// Opens File Explorer with the program selected.
fn open_location(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn();
}

fn duration(secs: i64) -> String {
    format!("{}h {:02}m {:02}s", secs / 3600, secs % 3600 / 60, secs % 60)
}

impl eframe::App for Stats {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Refresh the numbers while the window is open.
        ctx.request_repaint_after(Duration::from_secs(5));

        // Added before the central panel so that it keeps its space.
        if matches!(self.period, Period::Today | Period::Custom) {
            egui::TopBottomPanel::bottom("pc").show(ctx, |ui| {
                if let Ok(secs) = self.pc_time() {
                    ui.label(format!("PC on: {}", duration(secs)));
                }
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (period, name) in [
                    (Period::Today, "Today"),
                    (Period::Week, "This week"),
                    (Period::Month, "This month"),
                    (Period::Year, "This year"),
                    (Period::All, "All time"),
                    (Period::Custom, "Custom"),
                ] {
                    ui.selectable_value(&mut self.period, period, name);
                }
            });
            if self.period == Period::Custom {
                ui.horizontal(|ui| {
                    ui.label("From");
                    ui.add(egui::TextEdit::singleline(&mut self.from).desired_width(90.0));
                    ui.label("to");
                    ui.add(egui::TextEdit::singleline(&mut self.to).desired_width(90.0));
                    ui.label("(YYYY-MM-DD)");
                });
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.exclude_idle, "Exclude idle time");
                ui.checkbox(&mut self.sort_by_name, "Sort by name");
            });
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search apps"));
            let groups = groups::load(&self.db).unwrap_or_default();
            groups::bar(ui, &self.db, &groups, &mut self.group, &mut self.editor);
            ui.separator();

            match self.rows() {
                Ok(rows) => {
                    if let Some(rename) = self.list(ui, &rows, &groups) {
                        self.renaming = Some(rename);
                    }
                }
                Err(error) => {
                    ui.label(format!("Could not read the data: {error}"));
                }
            }
        });
        self.rename_window(ctx);
        groups::editor_window(ctx, &self.db, &mut self.editor);
    }
}

pub fn run() {
    let db = Connection::open(crate::tray::database_path()).expect("could not open the database");
    groups::init(&db).expect("could not set up groups");
    let today: String = db
        .query_row("SELECT date('now','localtime')", [], |row| row.get(0))
        .expect("could not read the date");
    let app = Stats {
        db,
        period: Period::Today,
        from: today.clone(),
        to: today,
        exclude_idle: false,
        sort_by_name: false,
        search: String::new(),
        renaming: None,
        group: None,
        editor: None,
    };
    if let Err(error) = eframe::run_native(
        "Chronos Stats",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(app))),
    ) {
        eprintln!("Could not open the stats window: {error}");
    }
}