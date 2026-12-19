//! Zentraler Skin-Speicher, den sich Launcher und Client teilen (entspricht src/launcher/skins.js).
//!   %APPDATA%\.crafterclient\skins\skins.json  +  <id>.png pro Skin
//! Launcher und Client dürfen beide schreiben: bei jeder Aktion wird neu gelesen und atomar geschrieben.
//! PNGs ohne Eintrag im Index (z. B. vom Client in den Ordner gelegt) werden beim Lesen übernommen.
use anyhow::{anyhow, bail, Result};
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: usize = 1024 * 1024;
const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }
fn new_id() -> String { let mut b = [0u8; 6]; rand::thread_rng().fill_bytes(&mut b); hex::encode(b) }
pub fn sha256_hex(b: &[u8]) -> String { hex::encode(Sha256::digest(b)) }
fn clean_name(n: &str) -> String { n.trim().chars().take(32).collect() }
fn safe_file(f: &str) -> bool { Regex::new(r"(?i)^[A-Za-z0-9._ -]+\.png$").unwrap().is_match(f) }
fn classic() -> String { "classic".into() }
fn manual() -> String { "manual".into() }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SkinEntry {
    pub id: String,
    pub name: String,
    #[serde(default = "classic")]
    pub model: String,
    pub file: String,
    #[serde(default = "manual")]
    pub source: String,
    #[serde(default)]
    pub added_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Index {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    skins: Vec<SkinEntry>,
}

#[allow(dead_code)]
pub struct Selected { pub id: String, pub name: String, pub model: String, pub bytes: Vec<u8> }

#[derive(Clone)]
pub struct SkinStore { dir: PathBuf }

/// Prüft PNG-Signatur und Größe: 64×64 (neu) oder 64×32 (alt), auch hochauflösend (Vielfache davon).
pub fn check_png(b: &[u8]) -> Result<(u32, u32)> {
    if b.len() < 24 || b[..8] != PNG_SIG { bail!("Das ist keine PNG-Datei."); }
    if b.len() > MAX_BYTES { bail!("Die Datei ist zu groß (max. 1 MB)."); }
    let w = u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
    let h = u32::from_be_bytes([b[20], b[21], b[22], b[23]]);
    if w < 64 || w % 64 != 0 || (h != w && h != w / 2) {
        bail!("Ungültige Skin-Größe ({w}×{h}). Erlaubt: 64×64 oder 64×32.");
    }
    Ok((w, h))
}

impl SkinStore {
    pub fn new(dir: PathBuf) -> Self { Self { dir } }
    pub fn dir(&self) -> &PathBuf { &self.dir }
    fn index_file(&self) -> PathBuf { self.dir.join("skins.json") }

    fn read(&self) -> Index {
        fs::read(self.index_file()).ok().and_then(|b| serde_json::from_slice::<Index>(&b).ok())
            .map(|mut i| { i.version = 1; i }).unwrap_or(Index { version: 1, ..Default::default() })
    }

    fn write(&self, d: &Index) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("skins.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(d)?)?;
        fs::rename(tmp, self.index_file())?;
        Ok(())
    }

    /// Gleicht den Index mit dem Ordner ab: fehlende Dateien raus, fremde PNGs rein.
    fn sync(&self, d: &mut Index) -> bool {
        let mut changed = false;
        let _ = fs::create_dir_all(&self.dir);
        let before = d.skins.len();
        d.skins.retain(|s| safe_file(&s.file) && self.dir.join(&s.file).exists());
        if d.skins.len() != before { changed = true; }
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let f = e.file_name().to_string_lossy().to_string();
                if !f.to_lowercase().ends_with(".png") || d.skins.iter().any(|s| s.file == f) { continue; }
                let Ok(buf) = fs::read(e.path()) else { continue };
                if check_png(&buf).is_err() { continue; } // keine gültige Skin-Datei
                let name: String = f[..f.len() - 4].chars().take(32).collect();
                d.skins.push(SkinEntry { id: new_id(), name: if name.is_empty() { "Skin".into() } else { name }, model: classic(),
                    file: f, source: "client".into(), added_at: now_ms(), sha256: None, extra: Map::new() });
                changed = true;
            }
        }
        if let Some(sel) = &d.selected {
            if !d.skins.iter().any(|s| &s.id == sel) { d.selected = None; changed = true; }
        }
        changed
    }

    fn load(&self) -> Index {
        let mut d = self.read();
        if self.sync(&mut d) { let _ = self.write(&d); }
        d
    }

    fn hash_of(&self, s: &mut SkinEntry) -> Option<String> {
        if s.sha256.is_none() { s.sha256 = fs::read(self.dir.join(&s.file)).ok().map(|b| sha256_hex(&b)); }
        s.sha256.clone()
    }

    /// (gewählte ID, Skins)
    pub fn list(&self) -> (Option<String>, Vec<SkinEntry>) {
        let mut d = self.load();
        for s in &mut d.skins { self.hash_of(s); }
        (d.selected, d.skins)
    }

    pub fn read_png(&self, id: &str) -> Option<Vec<u8>> {
        let d = self.load();
        let s = d.skins.iter().find(|s| s.id == id)?;
        fs::read(self.dir.join(&s.file)).ok()
    }

    /// Fügt einen Skin hinzu. Ist exakt dieselbe Datei schon da, entsteht kein Duplikat.
    pub fn add(&self, name: &str, model: &str, source: &str, bytes: &[u8], select: bool) -> Result<String> {
        check_png(bytes)?;
        let model = if model == "slim" { "slim" } else { "classic" };
        let name = { let n = clean_name(name); if n.is_empty() { "Skin".to_string() } else { n } };
        let mut d = self.load();
        let hash = sha256_hex(bytes);
        let mut found = None;
        for (i, s) in d.skins.iter_mut().enumerate() { if self.hash_of(s).as_deref() == Some(&hash) { found = Some(i); break; } }
        let id = match found {
            Some(i) => { if source == "microsoft" { d.skins[i].model = model.into(); } d.skins[i].id.clone() }
            None => {
                let id = new_id();
                let file = format!("{id}.png");
                fs::create_dir_all(&self.dir)?;
                fs::write(self.dir.join(&file), bytes)?;
                d.skins.push(SkinEntry { id: id.clone(), name, model: model.into(), file, source: source.into(), added_at: now_ms(), sha256: Some(hash), extra: Map::new() });
                id
            }
        };
        if select { d.selected = Some(id.clone()); }
        self.write(&d)?;
        Ok(id)
    }

    /// Zusatzinfos eines Skins merken (z. B. Quelle, Zeichner, Lizenz). Unbekannte Felder bleiben für andere Programme erhalten.
    pub fn set_meta(&self, id: &str, key: &str, value: Value) -> Result<()> {
        let mut d = self.load();
        if let Some(s) = d.skins.iter_mut().find(|x| x.id == id) { s.extra.insert(key.into(), value); self.write(&d)?; }
        Ok(())
    }

    pub fn select(&self, id: &str) -> Result<()> {
        let mut d = self.load();
        if !d.skins.iter().any(|s| s.id == id) { bail!("Diesen Skin gibt es nicht (mehr)."); }
        d.selected = Some(id.into());
        self.write(&d)
    }

    /// Der ausgewählte Skin samt PNG-Daten (für das Spiel); `None`, wenn keiner gewählt ist.
    pub fn get_selected(&self) -> Option<Selected> {
        let d = self.load();
        let s = d.skins.iter().find(|x| Some(&x.id) == d.selected.as_ref())?;
        let bytes = fs::read(self.dir.join(&s.file)).ok()?;
        Some(Selected { id: s.id.clone(), name: s.name.clone(), model: s.model.clone(), bytes })
    }

    pub fn update(&self, id: &str, name: Option<&str>, model: Option<&str>, bytes: Option<&[u8]>) -> Result<()> {
        let mut d = self.load();
        let s = d.skins.iter_mut().find(|x| x.id == id).ok_or_else(|| anyhow!("Diesen Skin gibt es nicht (mehr)."))?;
        if let Some(b) = bytes {
            check_png(b)?;
            fs::write(self.dir.join(&s.file), b)?;
            s.sha256 = None;
            if s.source == "default" { s.source = "manual".into(); }
        }
        if let Some(n) = name {
            let n = clean_name(n);
            if n.is_empty() { bail!("Der Name muss 1–32 Zeichen lang sein."); }
            if n != s.name && s.source == "default" { s.source = "manual".into(); } // umbenannter Standard-Skin wird zum eigenen
            s.name = n;
        }
        if let Some(m) = model {
            if m != "classic" && m != "slim" { bail!("Ungültiges Modell."); }
            s.model = m.into();
        }
        self.write(&d)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut d = self.load();
        let Some(s) = d.skins.iter().find(|x| x.id == id).cloned() else { return Ok(()) };
        let _ = fs::remove_file(self.dir.join(&s.file));
        d.skins.retain(|x| x.id != id);
        if d.selected.as_deref() == Some(id) { d.selected = None; }
        self.write(&d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut v = PNG_SIG.to_vec();
        v.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    #[test]
    fn png_check() {
        assert!(check_png(&png(64, 64)).is_ok());
        assert!(check_png(&png(64, 32)).is_ok());
        assert!(check_png(&png(128, 128)).is_ok());
        assert!(check_png(&png(64, 48)).is_err());
        assert!(check_png(&png(100, 100)).is_err());
        assert!(check_png(b"kein png, aber lang genug fuer den kopf!!").is_err());
    }

    #[test]
    fn store_roundtrip_and_foreign_png() {
        let dir = std::env::temp_dir().join(format!("cl-skin-{}", new_id()));
        let st = SkinStore::new(dir.clone());
        let a = png(64, 64);
        let id = st.add("  Mein Skin  ", "slim", "manual", &a, true).unwrap();
        // gleiche Datei -> kein Duplikat
        assert_eq!(st.add("anders", "classic", "manual", &a, false).unwrap(), id);
        let (sel, list) = st.list();
        assert_eq!(sel.as_deref(), Some(id.as_str()));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Mein Skin");
        assert_eq!(list[0].model, "slim");
        // fremde PNG im Ordner wird übernommen, kaputte nicht
        let mut b = png(64, 32); b.push(7);
        fs::write(dir.join("vom-client.png"), &b).unwrap();
        fs::write(dir.join("kaputt.png"), b"nope").unwrap();
        let (_, list) = st.list();
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|s| s.name == "vom-client" && s.source == "client"));
        // Umbenennen eines Standard-Skins macht ihn zum eigenen
        let did = st.add("Steve", "classic", "default", &png(64, 64).iter().chain(&[1u8]).cloned().collect::<Vec<_>>(), false).unwrap();
        st.update(&did, Some("Steve 2"), None, None).unwrap();
        assert_eq!(st.list().1.iter().find(|s| s.id == did).unwrap().source, "manual");
        assert!(st.update(&did, Some("   "), None, None).is_err());
        st.remove(&id).unwrap();
        assert_eq!(st.list().0, None);
        let _ = fs::remove_dir_all(dir);
    }
}
