//! Versionsdaten von Mojang (entspricht src/launcher/mojang.js).
use crate::util::{fetch_json, read_json_safe, write_json};
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::path::Path;

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Holt die Versionsdaten von Mojang; ohne Internet wird die zuletzt gespeicherte Kopie genutzt.
pub fn get_version_json(game_dir: &Path, mc: &str) -> Result<Value> {
    let cache = game_dir.join("versions").join(mc).join(format!("{mc}.json"));
    let online = (|| -> Result<Value> {
        let manifest = fetch_json(MANIFEST)?;
        let entry = manifest["versions"]
            .as_array()
            .and_then(|v| v.iter().find(|v| v["id"] == mc))
            .ok_or_else(|| anyhow!("Minecraft {mc} steht nicht im Mojang-Manifest."))?;
        let json = fetch_json(entry["url"].as_str().unwrap_or(""))?;
        write_json(&cache, &json)?;
        Ok(json)
    })();
    match online {
        Ok(j) => Ok(j),
        Err(e) => read_json_safe(&cache).ok_or(e),
    }
}

/// Alle Release-Versionen (neueste zuerst, wie im Manifest).
pub fn release_versions() -> Result<Vec<String>> {
    let m = fetch_json(MANIFEST)?;
    Ok(m["versions"].as_array().map(|a| a.iter().filter(|v| v["type"] == "release").filter_map(|v| v["id"].as_str().map(String::from)).collect()).unwrap_or_default())
}
