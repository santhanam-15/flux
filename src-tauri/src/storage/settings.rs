use rusqlite::OptionalExtension;

use crate::core::errors::FluxError;
use crate::core::models::AppSettings;
use crate::storage::database::Database;

const SETTINGS_KEY: &str = "app_settings_v1";

pub fn load_settings(db: &Database) -> Result<AppSettings, FluxError> {
    db.with_conn(|conn| {
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [SETTINGS_KEY],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => {
                let defaults = AppSettings::default();
                let json = serde_json::to_string(&defaults)?;
                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                    [SETTINGS_KEY, &json],
                )?;
                Ok(defaults)
            }
        }
    })
}

pub fn save_settings(db: &Database, settings: &AppSettings) -> Result<(), FluxError> {
    let json = serde_json::to_string(settings)?;
    db.with_conn(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            [SETTINGS_KEY, &json],
        )?;
        Ok(())
    })
}
