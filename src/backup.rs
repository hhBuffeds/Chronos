//! CSV export, backup and restore.
use rusqlite::Connection;
use std::{fs, path::Path};

type Done = Result<(), Box<dyn std::error::Error>>;

pub fn export_csv(db: &Connection, target: &Path) -> Done {
    let quote = |text: String| format!("\"{}\"", text.replace('"', "\"\""));
    let mut query = db.prepare(
        "SELECT IFNULL(name, app), type, idle,
                datetime(start_time, 'unixepoch', 'localtime'),
                datetime(end_time, 'unixepoch', 'localtime'),
                end_time - start_time
         FROM (SELECT app, 'focused' AS type, idle, start_time, end_time FROM sessions
               UNION ALL
               SELECT app, 'background', idle, start_time, end_time FROM background_sessions)
         LEFT JOIN prefs USING (app)
         ORDER BY start_time",
    )?;
    // The first character tells Excel the file is UTF-8.
    let mut csv = String::from("\u{feff}app,type,idle,start,end,seconds\r\n");
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        csv += &format!(
            "{},{},{},{},{},{}\r\n",
            quote(row.get(0)?),
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, i64>(5)?,
        );
    }
    fs::write(target, csv)?;
    Ok(())
}

pub fn back_up(db: &Connection, target: &Path) -> Done {
    if target == crate::settings::database_path() {
        return Err("choose a different file from the one in use".into());
    }
    // The save dialog has already asked about overwriting.
    if target.exists() {
        fs::remove_file(target)?;
    }
    db.execute("VACUUM INTO ?1", [target.to_string_lossy()])?;
    Ok(())
}

/// Replaces the recorded data with the backup. Nothing changes if it fails.
pub fn restore(db: &Connection, source: &Path) -> Done {
    db.execute("ATTACH DATABASE ?1 AS old", [source.to_string_lossy()])?;
    let mut sql = String::from("BEGIN;");
    for (table, columns) in [
        ("sessions", "id, app, start_time, end_time, idle"),
        ("background_sessions", "id, app, start_time, end_time, idle"),
        ("pc_sessions", "id, start_time, end_time"),
        ("prefs", "app, focus_only, hidden, name, group_id"),
        ("paths", "app, path"),
        ("app_groups", "id, name, color, excluded"),
    ] {
        sql += &format!(
            "DELETE FROM main.{table};
             INSERT INTO main.{table} ({columns}) SELECT {columns} FROM old.{table};"
        );
    }
    // "reset" tells the tracker to start fresh.
    sql += "INSERT OR IGNORE INTO main.settings VALUES ('reset', 0);
            UPDATE main.settings SET value = value + 1 WHERE key = 'reset';
            COMMIT;";
    let result = db.execute_batch(&sql);
    if result.is_err() {
        let _ = db.execute_batch("ROLLBACK");
    }
    db.execute_batch("DETACH DATABASE old")?;
    Ok(result?)
}
