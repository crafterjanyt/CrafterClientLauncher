//! Ordner (wie in Electron: appData/.crafterclient und userData = appData/crafter-launcher).
use std::path::PathBuf;

fn app_data() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from("."))
}
pub fn game_dir() -> PathBuf { app_data().join(".crafterclient") }
pub fn user_data() -> PathBuf { app_data().join("crafter-launcher") }
pub fn settings_file() -> PathBuf { user_data().join("settings.json") }
pub fn instances_file() -> PathBuf { user_data().join("instances.json") }
pub fn account_file() -> PathBuf { user_data().join("account.json") }
pub fn account_skins_dir() -> PathBuf { user_data().join("account-skins") }
pub fn tokens_file() -> PathBuf { user_data().join("account-tokens-rs.json") }
