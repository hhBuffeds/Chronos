use crate::groups::{self, Group};
use crate::settings::Settings;
use eframe::egui;
use rusqlite::{params, Connection};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Period { Today, Week, Month, Year, All, Custom }

#[derive(Clone, Copy, PartialEq)]
enum Sort { Most, Least, Name, Recent }

struct Stats {
    db: Connection,
    period: Period,
    from: String,
    to: String,
    exclude_idle: bool,
    settings: Settings,
    sort: Sort,
    search: String,
    /// The app being renamed and the text typed so far.
    renaming: Option<(String, String)>,
    /// Selected group filter; None shows every app.
    group: Option<i64>,
    editor: Option<groups::Editor>,
    /// Icons already loaded, by program path.
    icons: std::cell::RefCell<std::collections::HashMap<String, Option<egui::TextureHandle>>>,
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
    /// When the app was last focused (0 if never in this period).
    used: i64,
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
                    SUM((1 - f) * (MIN(end_time, hi) - MAX(start_time, lo))) AS background,
                    MAX(f * MIN(end_time, hi)) AS used
                FROM times, range
                WHERE end_time > lo AND start_time < hi AND (idle = 0 OR ?3 = 0)
                GROUP BY app)
             SELECT app, focused, background, IFNULL(focus_only, 0), IFNULL(hidden, 0),
                    IFNULL(name, app), path, group_id, used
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
                used: r.get(8)?,
            })
        })?;
        let mut rows: Vec<Row> = rows.collect::<rusqlite::Result<_>>()?;
        match self.sort {
            Sort::Most => rows.sort_by_key(|r| std::cmp::Reverse(r.counted())),
            Sort::Least => rows.sort_by_key(Row::counted),
            Sort::Name => rows.sort_by_key(|r| r.label.to_lowercase()),
            Sort::Recent => rows.sort_by_key(|r| std::cmp::Reverse(r.used)),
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

        ui.label(
            egui::RichText::new(format!("Time in focus: {}", duration(focused)))
                .family(crate::look::bold())
                .size(24.0),
        );
        egui::ScrollArea::vertical().show(ui, |ui| {
            for r in shown.iter().copied().filter(|r| r.label.to_lowercase().contains(&search)) {
                let mode = if r.focus_only { "  (focus only)" } else { "" };
                let color = groups
                    .iter()
                    .find(|g| Some(g.id) == r.group)
                    .map_or(crate::look::ACCENT, Group::color32);
                let icon = r.path.as_ref().and_then(|path| {
                    self.icons
                        .borrow_mut()
                        .entry(path.clone())
                        .or_insert_with(|| crate::look::icon(ui.ctx(), path))
                        .clone()
                });
                let card = egui::Frame::new()
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let size = egui::vec2(28.0, 28.0);
                            match &icon {
                                Some(texture) => {
                                    ui.add(egui::Image::new((texture.id(), size)));
                                }
                                None => {
                                    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                                    ui.painter().circle_filled(area.center(), 12.0, color);
                                }
                            }
                            ui.label(egui::RichText::new(&r.label).family(crate::look::bold()));
                            if r.focus_only {
                                ui.weak("focus only");
                            }
                            let right = egui::Layout::right_to_left(egui::Align::Center);
                            ui.with_layout(right, |ui| ui.label(duration(r.counted())));
                        });
                        ui.add(
                            egui::ProgressBar::new(r.counted() as f32 / longest as f32)
                                .desired_height(4.0)
                                .fill(color),
                        );
                    });
                let response = card.response.interact(egui::Sense::click());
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

        // Side and bottom panels go before the central panel.
        if self.settings.show(ctx, &mut self.db) {
            self.group = None;
        }
        if self.settings.page.is_some() {
            return;
        }
        if matches!(self.period, Period::Today | Period::Custom) {
            egui::TopBottomPanel::bottom("pc").show(ctx, |ui| {
                if let Ok(secs) = self.pc_time() {
                    ui.label(format!("PC on: {}", duration(secs)));
                }
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("☰").on_hover_text("Settings").clicked() {
                    self.settings.open = !self.settings.open;
                }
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
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search apps"));
                ui.menu_button("Sort", |ui| {
                    for (sort, name) in [
                        (Sort::Most, "Most time"),
                        (Sort::Least, "Least time"),
                        (Sort::Name, "Name"),
                        (Sort::Recent, "Recently used"),
                    ] {
                        ui.radio_value(&mut self.sort, sort, name);
                    }
                });
                ui.checkbox(&mut self.exclude_idle, "Exclude idle");
            });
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
    let db = Connection::open(crate::settings::database_path()).expect("could not open the database");
    groups::init(&db).expect("could not set up groups");
    let today: String = db
        .query_row("SELECT date('now','localtime')", [], |row| row.get(0))
        .expect("could not read the date");
    crate::settings::init(&db).expect("could not set up settings");
    let settings = Settings::load(&db);
    let light = settings.light;
    let app = Stats {
        settings,
        db,
        period: Period::Today,
        from: today.clone(),
        to: today,
        exclude_idle: false,
        sort: Sort::Most,
        search: String::new(),
        renaming: None,
        group: None,
        editor: None,
        icons: Default::default(),
    };
    if let Err(error) = eframe::run_native(
        "Chronos Stats",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([680.0, 720.0])
                .with_icon(egui::IconData {
                    rgba: include_bytes!("../assets/icon256.rgba").to_vec(),
                    width: 256,
                    height: 256,
                }),
            ..Default::default()
        },
        Box::new(|cc| {
            crate::look::apply(&cc.egui_ctx);
            crate::look::set_light(&cc.egui_ctx, light);
            Ok(Box::new(app))
        }),
    ) {
        eprintln!("Could not open the stats window: {error}");
    }
}
