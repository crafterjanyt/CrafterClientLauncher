//! Skin-Suche nach Spielernamen über die offiziellen Mojang-Schnittstellen (entspricht skinsearch.js).
//!   Name -> UUID     api.minecraftservices.com (Ersatz: api.mojang.com)
//!   UUID -> Skin-URL sessionserver.mojang.com
//!   URL  -> PNG      textures.minecraft.net
//! Ergebnisse werden zwischengespeichert (Mojang erlaubt nur wenige Abfragen pro Minute).
use crate::skinstore::{check_png, sha256_hex};
use crate::util::client;
use anyhow::{anyhow, bail, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use regex::Regex;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FRESH_MS: u64 = 6 * 60 * 60 * 1000; // so lange gilt ein Treffer als aktuell
const MAX_STALE_MS: u64 = 14 * 24 * 60 * 60 * 1000; // so lange darf ein alter Treffer notfalls dienen (z. B. offline)
pub const DEFAULT_SUGGESTED: [&str; 4] = ["Bastighg", "Dinnerbone", "jeb_", "Notch"];

#[derive(Debug)]
pub struct NotFound(pub String);
impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Einen Spieler mit dem Namen „{}“ gibt es nicht.", self.0) }
}
impl std::error::Error for NotFound {}

#[derive(Clone, Debug)]
pub struct Found { pub name: String, pub uuid: String, pub model: String, pub png: Vec<u8>, pub sha256: String }

pub fn name_ok(n: &str) -> bool { Regex::new(r"^[A-Za-z0-9_]{1,16}$").unwrap().is_match(n) }
fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

fn get(url: &str, secs: u64) -> Result<reqwest::blocking::Response> {
    client().get(url).timeout(Duration::from_secs(secs)).send().map_err(|_| anyhow!("Keine Verbindung zu Mojang. Prüfe dein Internet."))
}

fn name_to_profile(name: &str) -> Result<(String, String)> {
    let urls = [
        format!("https://api.minecraftservices.com/minecraft/profile/lookup/name/{name}"),
        format!("https://api.mojang.com/users/profiles/minecraft/{name}"),
    ];
    let mut last = 0u16;
    for u in urls {
        let res = get(&u, 10)?;
        let st = res.status().as_u16();
        if st == 200 {
            if let Ok(d) = res.json::<Value>() {
                let id = d["id"].as_str().unwrap_or("").to_lowercase();
                if Regex::new(r"^[0-9a-f]{32}$").unwrap().is_match(&id) {
                    return Ok((id, d["name"].as_str().unwrap_or(name).to_string()));
                }
            }
        }
        if st == 404 || st == 204 { return Err(NotFound(name.into()).into()); }
        last = st;
    }
    if last == 429 { bail!("Mojang hat gerade zu viele Anfragen erhalten. Probiere es in einer Minute noch einmal."); }
    bail!("Der Spieler konnte nicht gesucht werden (Fehler {}).", if last == 0 { "unbekannt".into() } else { last.to_string() })
}

fn profile_to_skin(id: &str, name: &str) -> Result<(String, Vec<u8>)> {
    let res = get(&format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}"), 10)?;
    let st = res.status().as_u16();
    if st == 429 { bail!("Mojang hat gerade zu viele Anfragen erhalten. Probiere es in einer Minute noch einmal."); }
    if st == 204 || st == 404 { return Err(NotFound(name.into()).into()); }
    if !res.status().is_success() { bail!("Der Skin konnte nicht geladen werden (Fehler {st})."); }
    let prof: Value = res.json()?;
    let tex: Option<Value> = prof["properties"].as_array()
        .and_then(|p| p.iter().find(|p| p["name"] == "textures"))
        .and_then(|p| p["value"].as_str()).and_then(|v| B64.decode(v).ok())
        .and_then(|v| serde_json::from_slice::<Value>(&v).ok());
    let skin = tex.as_ref().map(|t| t["textures"]["SKIN"].clone()).filter(|s| s["url"].is_string());
    let Some(skin) = skin else { bail!("„{name}“ hat keinen eigenen Skin (es wird der Standard-Skin benutzt).") };
    let model = if skin["metadata"]["model"] == "slim" { "slim" } else { "classic" };
    let png = crate::msauth::download_skin_png(skin["url"].as_str().unwrap_or(""))?;
    check_png(&png)?;
    Ok((model.into(), png))
}

#[derive(Clone)]
pub struct SkinSearch { dir: PathBuf }

impl SkinSearch {
    pub fn new(dir: PathBuf) -> Self { Self { dir } }
    fn file(&self, name: &str) -> PathBuf { self.dir.join(format!("{}.json", name.to_lowercase())) }

    fn read_cache(&self, name: &str) -> Option<(u64, Found)> {
        let d: Value = serde_json::from_slice(&fs::read(self.file(name)).ok()?).ok()?;
        let png = B64.decode(d["png"].as_str()?).ok()?;
        check_png(&png).ok()?;
        let f = Found { name: d["name"].as_str()?.into(), uuid: d["uuid"].as_str()?.into(),
            model: if d["model"] == "slim" { "slim" } else { "classic" }.into(), sha256: sha256_hex(&png), png };
        Some((d["ts"].as_u64().unwrap_or(0), f))
    }

    fn write_cache(&self, f: &Found) {
        let _ = fs::create_dir_all(&self.dir);
        let v = json!({ "ts": now_ms(), "name": f.name, "uuid": f.uuid, "model": f.model, "png": B64.encode(&f.png) });
        let _ = fs::write(self.file(&f.name), v.to_string());
    }

    /// Alle Namen, die auf diesem PC schon einmal gefunden wurden (für die Teilsuche).
    pub fn known(&self) -> Vec<String> {
        let mut out = vec![];
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                if e.path().extension().map(|x| x != "json").unwrap_or(true) { continue; }
                if let Some(d) = fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
                    if let Some(n) = d["name"].as_str().filter(|n| name_ok(n)) { out.push(n.to_string()); }
                }
            }
        }
        out
    }

    /// Sucht einen Spieler. Fehler mit lesbarer Meldung.
    pub fn find(&self, raw: &str) -> Result<Found> {
        let name = raw.trim();
        if !name_ok(name) { bail!("Spielernamen bestehen nur aus Buchstaben, Zahlen und _ (höchstens 16 Zeichen)."); }
        let cached = self.read_cache(name);
        if let Some((ts, f)) = &cached { if now_ms().saturating_sub(*ts) < FRESH_MS { return Ok(f.clone()); } }
        let online = (|| -> Result<Found> {
            let (id, real) = name_to_profile(name)?;
            let (model, png) = profile_to_skin(&id, &real)?;
            let sha256 = sha256_hex(&png);
            let f = Found { name: real, uuid: id, model, png, sha256 };
            self.write_cache(&f);
            Ok(f)
        })();
        match online {
            Ok(f) => Ok(f),
            Err(e) => match cached {
                // Mojang kurz nicht erreichbar / begrenzt: ein älterer Treffer ist besser als nichts
                Some((ts, f)) if e.downcast_ref::<NotFound>().is_none() && now_ms().saturating_sub(ts) < MAX_STALE_MS => Ok(f),
                _ => Err(e),
            },
        }
    }
}

/// Vorgeschlagene Spielernamen: aus der skins.json im Internet (SKINS_URL), sonst die eingebaute Liste.
pub fn suggested() -> Vec<String> {
    let url = crate::config::SKINS_URL;
    if url.to_lowercase().starts_with("https://") {
        if let Ok(res) = client().get(url).timeout(Duration::from_secs(8)).send() {
            if res.status().is_success() {
                if let Ok(d) = res.json::<Value>() {
                    let list = if d.is_array() { d.as_array().cloned() } else { d["players"].as_array().cloned() }.unwrap_or_default();
                    let mut names: Vec<String> = vec![];
                    for n in list.iter().filter_map(Value::as_str) {
                        let n = n.trim().to_string();
                        if name_ok(&n) && !names.contains(&n) { names.push(n); }
                    }
                    names.truncate(300);
                    if !names.is_empty() { return names; }
                }
            }
        }
    }
    DEFAULT_SUGGESTED.iter().map(|s| s.to_string()).collect()
}
