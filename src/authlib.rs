//! Holt authlib-injector (Java-Agent, der die Skin-Abfragen des Spiels umleitet) und prüft die Prüfsumme
//! (entspricht authlib.js). Ohne Internet wird eine schon geladene Kopie genutzt.
use crate::util::client;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SOURCES: [&str; 2] = [
    "https://authlib-injector.yushi.moe/artifact/latest.json",
    "https://bmclapi2.bangbang93.com/mirrors/authlib-injector/artifact/latest.json",
];

fn get(url: &str, secs: u64) -> Result<reqwest::blocking::Response> {
    let r = client().get(url).timeout(Duration::from_secs(secs)).send()?;
    if !r.status().is_success() { bail!("HTTP {}", r.status().as_u16()); }
    Ok(r)
}

pub fn ensure_injector(dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let dest = dir.join("authlib-injector.jar");
    let sum_file = dir.join("authlib-injector.jar.sha256");
    let mut last: Option<anyhow::Error> = None;
    for src in SOURCES {
        let attempt = (|| -> Result<PathBuf> {
            let info: Value = get(src, 8)?.json()?;
            let want = info["checksums"]["sha256"].as_str().unwrap_or("").to_lowercase();
            let url = info["download_url"].as_str().ok_or_else(|| anyhow!("Ungültige Versionsdaten"))?;
            if want.len() != 64 { bail!("Ungültige Versionsdaten"); }
            if dest.exists() && fs::read_to_string(&sum_file).map(|s| s.trim() == want).unwrap_or(false) { return Ok(dest.clone()); }
            let buf = get(url, 60)?.bytes()?;
            if hex::encode(Sha256::digest(&buf)) != want { bail!("Prüfsumme stimmt nicht"); }
            let part = dir.join("authlib-injector.jar.part");
            fs::write(&part, &buf)?;
            if fs::rename(&part, &dest).is_err() {
                // Die Jar wird gerade von einer laufenden Instanz benutzt (Windows sperrt sie): vorhandene weiter verwenden
                let _ = fs::remove_file(&part);
                if dest.exists() { return Ok(dest.clone()); }
                bail!("Datei konnte nicht ersetzt werden");
            }
            fs::write(&sum_file, &want)?;
            Ok(dest.clone())
        })();
        match attempt { Ok(p) => return Ok(p), Err(e) => last = Some(e) }
    }
    if dest.exists() { return Ok(dest); } // offline: alte Kopie
    bail!("authlib-injector konnte nicht geladen werden ({})", last.map(|e| e.to_string()).unwrap_or_else(|| "kein Netz".into()))
}
