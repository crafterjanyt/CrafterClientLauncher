//! Einstellungen (settings.json, gleiches Format wie die Electron-Version).
use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub player_name: String,
    pub ram_mb: u32,
    pub client_jar: String,
    pub online_mode: bool,
    pub upload_skin: bool,
    /// Beim Start nach Launcher-Updates suchen und sie installieren
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { player_name: "Player".into(), ram_mb: 4096, client_jar: String::new(), online_mode: true, upload_skin: true, auto_update: true }
    }
}

impl Settings {
    pub fn load() -> Self {
        fs::read(paths::settings_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        let f = paths::settings_file();
        fs::create_dir_all(f.parent().unwrap())?;
        fs::write(f, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}
