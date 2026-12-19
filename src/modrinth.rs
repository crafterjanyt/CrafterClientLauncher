//! Modrinth (Etappe 1: nur die Fabric API; Suche/Installation folgen in Etappe 3).
use crate::util::{fetch_json, read_json_safe, write_json};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::Path;

const API: &str = "https://api.modrinth.com/v2/project/fabric-api/version";

pub struct ApiFile {
    pub url: String,
    pub filename: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

fn from_json(v: &Value) -> Option<ApiFile> {
    Some(ApiFile {
        url: v["url"].as_str()?.to_string(),
        filename: v["filename"].as_str()?.to_string(),
        sha1: v["sha1"].as_str().map(String::from),
        size: v["size"].as_u64(),
    })
}

pub fn get_fabric_api_file(game_dir: &Path, mc: &str) -> Result<ApiFile> {
    let cache = game_dir.join("versions").join(format!("fabric-api-{mc}.json"));
    let online = (|| -> Result<ApiFile> {
        let q = format!(
            "loaders=%5B%22fabric%22%5D&game_versions=%5B%22{}%22%5D",
            mc.replace('.', "%2E")
        );
        let versions = fetch_json(&format!("{API}?{q}"))?;
        let list = versions.as_array().filter(|l| !l.is_empty())
            .ok_or_else(|| anyhow!("Für Minecraft {mc} gibt es noch keine Fabric API."))?;
        let best = list.iter().find(|v| v["version_type"] == "release").unwrap_or(&list[0]);
        let files = best["files"].as_array().cloned().unwrap_or_default();
        let f = files.iter().find(|f| f["primary"] == true).or(files.first())
            .ok_or_else(|| anyhow!("Fabric API ohne Datei."))?;
        let r = json!({
            "url": f["url"], "filename": f["filename"],
            "sha1": f["hashes"]["sha1"], "size": f["size"]
        });
        write_json(&cache, &r)?;
        from_json(&r).ok_or_else(|| anyhow!("Fabric API: unvollständige Antwort."))
    })();
    match online {
        Ok(f) => Ok(f),
        Err(e) => read_json_safe(&cache).and_then(|v| from_json(&v)).ok_or(e),
    }
}
