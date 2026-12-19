//! Festplatten-Cache für die Details installierter Inhalte (Name, Version, Autoren, Icon, Modrinth-Projekt).
//! So stehen die Daten beim Öffnen einer Instanz sofort da, statt erst nach dem Einlesen aller Dateien.
use crate::{content::Item, modhub::Meta, paths};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
    /// Kleines Icon als PNG (Base64)
    pub icon_png: Option<String>,
    pub sha1: Option<String>,
    pub meta: Option<Meta>,
    /// Lokale Details (fabric.mod.json) sind eingelesen
    pub local_done: bool,
}

impl Entry {
    pub fn icon_bytes(&self) -> Option<Vec<u8>> {
        base64::engine::general_purpose::STANDARD.decode(self.icon_png.as_ref()?).ok()
    }
    pub fn set_icon_rgba(&mut self, w: usize, h: usize, rgba: Vec<u8>) {
        let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) else { return };
        let mut buf = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut buf, image::ImageFormat::Png).is_ok() {
            self.icon_png = Some(base64::engine::general_purpose::STANDARD.encode(buf.into_inner()));
        }
    }
}

static CACHE: Mutex<Option<HashMap<String, Entry>>> = Mutex::new(None);

fn file() -> std::path::PathBuf { paths::user_data().join("mod-cache.json") }

fn with_map<R>(f: impl FnOnce(&mut HashMap<String, Entry>) -> R) -> R {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(|| {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    });
    f(m)
}

/// Schlüssel: Art + Dateiname (ohne .disabled) + Änderungszeit + Größe.
pub fn stamp(it: &Item, dir: &Path) -> Option<String> {
    let st = std::fs::metadata(dir.join(it.kind.dir()).join(&it.file)).ok()?;
    let mtime = st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    Some(format!("{}|{}|{}", it.key(), mtime, st.len()))
}

pub fn get(stamp: &str) -> Option<Entry> { with_map(|m| m.get(stamp).cloned()) }

pub fn update(stamp: &str, f: impl FnOnce(&mut Entry)) { with_map(|m| f(m.entry(stamp.to_string()).or_default())); }

/// Auf die Festplatte schreiben (nur Einträge, die noch gebraucht werden: höchstens 3000).
pub fn flush() {
    let bytes = with_map(|m| {
        if m.len() > 3000 { let drop: Vec<String> = m.keys().take(m.len() - 3000).cloned().collect(); for k in drop { m.remove(&k); } }
        serde_json::to_vec(m).ok()
    });
    if let Some(b) = bytes {
        let f = file();
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(Path::new(".")));
        let tmp = f.with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, &f); }
    }
}
