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

    /// (app, seconds). Sessions crossing a boundary are cut at it.
    fn totals(&self) -> rusqlite::Result<Vec<(String, i64)>> {
        let (first, last) = self.days()?;
        let order = if self.sort_by_name { "app COLLATE NOCASE" } else { "total DESC" };
        let sql = format!(
            "WITH range AS (SELECT
                CAST(strftime('%s', ?1, 'utc') AS INTEGER) AS lo,
                CAST(strftime('%s', ?2, '+1 day', 'utc') AS INTEGER) AS hi)
             SELECT app, SUM(MIN(end_time, hi) - MAX(start_time, lo)) AS total
             FROM sessions, range
             WHERE end_time > lo AND start_time < hi AND (idle = 0 OR ?3 = 0)
             GROUP BY app ORDER BY {order}"
        );
        let mut query = self.db.prepare(&sql)?;
        let rows = query.query_map(params![first, last, self.exclude_idle], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        rows.collect()
    }
}

fn duration(secs: i64) -> String {
    format!("{}h {:02}m {:02}s", secs / 3600, secs % 3600 / 60, secs % 60)
}

impl eframe::App for Stats {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Refresh the numbers while the window is open.
        ctx.request_repaint_after(Duration::from_secs(5));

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
            ui.separator();

            match self.totals() {
                Ok(apps) => {
                    let total: i64 = apps.iter().map(|a| a.1).sum();
                    let longest = apps.iter().map(|a| a.1).max().unwrap_or(1).max(1);
                    ui.heading(format!("Total: {}", duration(total)));
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for (app, secs) in &apps {
                            ui.label(format!("{app}  •  {}", duration(*secs)));
                            ui.add(egui::ProgressBar::new(*secs as f32 / longest as f32));
                        }
                    });
                }
                Err(error) => {
                    ui.label(format!("Could not read the data: {error}"));
                }
            }
        });
    }
}

pub fn run() {
    let db = Connection::open(crate::tray::database_path()).expect("could not open the database");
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
    };
    if let Err(error) = eframe::run_native(
        "Chronos",
        eframe::NativeOptions::default(),
        Box::new(|_| Ok(Box::new(app))),
    ) {
        eprintln!("Could not open the stats window: {error}");
    }
}
