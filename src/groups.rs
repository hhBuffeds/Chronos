//! User-made groups of apps, each with its own color.
use eframe::egui::{self, Color32, RichText};
use rusqlite::{params, Connection};

pub struct Group {
    pub id: i64,
    pub name: String,
    pub color: [u8; 3],
    pub excluded: bool,
}

impl Group {
    pub fn color32(&self) -> Color32 {
        Color32::from_rgb(self.color[0], self.color[1], self.color[2])
    }
}

/// The group being created (no id yet) or edited.
pub struct Editor {
    id: Option<i64>,
    name: String,
    color: [u8; 3],
    excluded: bool,
}

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "CREATE TABLE IF NOT EXISTS app_groups (
            id INTEGER PRIMARY KEY, name TEXT NOT NULL, color INTEGER NOT NULL)",
        [],
    )?;
    // Fails harmlessly if the column already exists.
    let _ = db.execute("ALTER TABLE prefs ADD COLUMN group_id INTEGER", []);
    let _ = db.execute(
        "ALTER TABLE app_groups ADD COLUMN excluded INTEGER NOT NULL DEFAULT 0",
        [],
    );
    Ok(())
}

pub fn load(db: &Connection) -> rusqlite::Result<Vec<Group>> {
    let mut query = db.prepare("SELECT id, name, color, excluded FROM app_groups ORDER BY name")?;
    let groups = query.query_map([], |row| {
        let color: u32 = row.get(2)?;
        let [_, r, g, b] = color.to_be_bytes();
        Ok(Group { id: row.get(0)?, name: row.get(1)?, color: [r, g, b], excluded: row.get(3)? })
    })?;
    groups.collect()
}

pub fn assign(db: &Connection, app: &str, group: Option<i64>) {
    let result = db.execute(
        "INSERT INTO prefs (app, group_id) VALUES (?1, ?2)
         ON CONFLICT(app) DO UPDATE SET group_id = ?2",
        params![app, group],
    );
    if let Err(error) = result {
        eprintln!("Could not set the group: {error}");
    }
}

/// The row of group buttons used to filter the list.
pub fn bar(
    ui: &mut egui::Ui,
    db: &Connection,
    groups: &[Group],
    selected: &mut Option<i64>,
    editor: &mut Option<Editor>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(selected, None, "All apps");
        for group in groups {
            let text = RichText::new(&group.name).color(group.color32()).strong();
            let button = ui.selectable_label(*selected == Some(group.id), text);
            if button.clicked() {
                *selected = Some(group.id);
            }
            button.context_menu(|ui| {
                if ui.button("Edit").clicked() {
                    *editor = Some(Editor {
                        id: Some(group.id),
                        name: group.name.clone(),
                        color: group.color,
                        excluded: group.excluded,
                    });
                    ui.close();
                }
                if ui.button("Delete group").clicked() {
                    let result = db
                        .execute("DELETE FROM app_groups WHERE id = ?1", [group.id])
                        .and_then(|_| {
                            db.execute("UPDATE prefs SET group_id = NULL WHERE group_id = ?1", [group.id])
                        });
                    if let Err(error) = result {
                        eprintln!("Could not delete the group: {error}");
                    }
                    if *selected == Some(group.id) {
                        *selected = None;
                    }
                    ui.close();
                }
            });
        }
        if ui.button("+ New group").clicked() {
            *editor = Some(Editor { id: None, name: String::new(), color: [235, 110, 75], excluded: false });
        }
    });
}

pub fn editor_window(ctx: &egui::Context, db: &Connection, editor: &mut Option<Editor>) {
    let Some(group) = editor else { return };
    let (mut save, mut cancel) = (false, false);
    egui::Window::new("Group")
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.add(egui::TextEdit::singleline(&mut group.name).hint_text("Name, e.g. Games"));
            ui.horizontal(|ui| {
                ui.label("Color");
                ui.color_edit_button_srgb(&mut group.color);
            });
            ui.checkbox(&mut group.excluded, "Hide from \"All apps\"");
            ui.horizontal(|ui| {
                let named = !group.name.trim().is_empty();
                save = ui.add_enabled(named, egui::Button::new("Save")).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
    if save {
        let [r, g, b] = group.color;
        let color = u32::from_be_bytes([0, r, g, b]);
        // A NULL id makes SQLite pick a new one.
        let result = db.execute(
            "INSERT OR REPLACE INTO app_groups (id, name, color, excluded) VALUES (?1, ?2, ?3, ?4)",
            params![group.id, group.name.trim(), color, group.excluded],
        );
        if let Err(error) = result {
            eprintln!("Could not save the group: {error}");
        }
    }
    if save || cancel {
        *editor = None;
    }
}