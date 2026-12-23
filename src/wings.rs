//! Wings-Bibliothek, die sich Launcher und CrafterClient teilen (entspricht src/launcher/wings.js):
//!
//!   %APPDATA%\.crafterclient\cosmetics\wings\
//!     library.json   <- { "selected": "<id>" | null, "wings": [ { id, name, format, model, texture, width, height, frames, frameMs,
//!                           animation?, descriptor?, mcmeta? } ] }
//!     <Name>\        <- EIN Ordner je Wings (bei Doppelten „Name 2“ …); Dateinamen in library.json sind „<Name>/<Datei>“
//!       model.json | model.geo.json     Modell (Java „Java Block/Item“ bzw. Bedrock/GeckoLib)
//!       texture.png | texture.webp      Textur (Breite bis 4096); höher als ein Bild = Animation, Bilder untereinander
//!       animation.anim.json             optional (nur Bedrock)
//!       descriptor.gek.json             optional, wird nur aufbewahrt
//!       texture.<png|webp>.mcmeta       optional
//!   Ältere Einträge mit Dateien direkt im wings-Ordner werden beim Lesen automatisch in einen eigenen Ordner verschoben.
//!
//! Launcher und Client dürfen beide schreiben: bei jeder Aktion neu lesen, atomar schreiben (.tmp, dann umbenennen),
//! unbekannte Felder bleiben erhalten. Der Client schreibt die Animationsdatei unter „animFile“, der Launcher unter „animation“.
use crate::cosmetics::{auto_frame_ms, clamp_frame_ms, DEFAULT_FRAME_MS};
use crate::wingmodel::{self as W, Mcmeta, TexInfo, WingModel};
use anyhow::{anyhow, bail, Result};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

fn one() -> u32 { 1 }
fn def_ms() -> u32 { DEFAULT_FRAME_MS }
fn java() -> String { "java".into() }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WingEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "java")]
    pub format: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub texture: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default = "one")]
    pub frames: u32,
    #[serde(default = "def_ms")]
    pub frame_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anim_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub descriptor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcmeta: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WingEntry {
    pub fn animated(&self) -> bool { self.frames > 1 }
    /// Aus der wings.json im Netz (nicht selbst hochgeladen)
    pub fn official(&self) -> bool { self.extra.get("official").and_then(Value::as_bool).unwrap_or(false) }
    pub fn category(&self) -> &str { self.extra.get("category").and_then(Value::as_str).unwrap_or("") }
    /// Ordner dieser Wings („Name“ aus „Name/model.json“), bei alten Einträgen ohne Ordner `None`
    pub fn folder(&self) -> Option<&str> { self.model.split_once('/').map(|(f, _)| f) }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Library {
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    wings: Vec<WingEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Alles, was zum Zeichnen einer Wings nötig ist
#[derive(Clone)]
pub struct WingAsset { pub entry: WingEntry, pub model: WingModel, pub tex: Vec<u8>, pub anim: Option<Value> }

/// Neue Wings (Bytes der Dateien, wie sie der Benutzer gewählt hat)
#[derive(Default)]
pub struct NewWings {
    pub name: String, pub model: Vec<u8>, pub texture: Vec<u8>, pub texture_ext: String,
    pub mcmeta: Option<String>, pub animation: Option<Vec<u8>>, pub descriptor: Option<Vec<u8>>, pub frame_ms: Option<u32>, pub select: bool,
}

/// Änderungen: `None` = unverändert. Bei `mcmeta`/`animation`/`descriptor` bedeutet `Some(None)` = entfernen.
#[derive(Default)]
pub struct WingUpdate {
    pub name: Option<String>, pub model: Option<Vec<u8>>, pub texture: Option<Vec<u8>>, pub texture_ext: Option<String>,
    pub mcmeta: Option<Option<String>>, pub animation: Option<Option<Vec<u8>>>, pub descriptor: Option<Option<Vec<u8>>>, pub frame_ms: Option<u32>,
}

/// Ergebnis der Prüfung aller mitgegebenen Teile
#[derive(Default)]
pub struct Checked { pub model: Option<WingModel>, pub mc: Option<Mcmeta>, pub tex: Option<TexInfo>, pub anim: Option<Value>, pub desc: Option<Value> }

// ---------- Dateinamen ----------
fn name_ok(n: &str) -> bool { !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ' ' | '-')) }
/// Ordnername: alles außer den für Windows verbotenen Zeichen, nicht „.“/„..“, nicht mit Punkt oder Leerzeichen am Ende
fn folder_ok(d: &str) -> bool {
    !d.is_empty() && !d.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) < 0x20) && d != "." && d != ".." && !d.ends_with(['.', ' '])
}
/// Dateiname relativ zum wings-Ordner: „datei“ (alt) oder „Ordner/datei“
pub fn safe_file(f: &str, exts: &[&str]) -> bool {
    let parts: Vec<&str> = f.split('/').collect();
    if parts.len() > 2 { return false; }
    let file = parts[parts.len() - 1];
    if !name_ok(file) || file == "." || file == ".." { return false; }
    if parts.len() == 2 && !folder_ok(parts[0]) { return false; }
    let l = f.to_lowercase();
    exts.iter().any(|e| l.ends_with(e))
}
fn reserved(n: &str) -> bool {
    let l = n.to_lowercase();
    matches!(l.as_str(), "con" | "prn" | "aux" | "nul") || ((l.starts_with("com") || l.starts_with("lpt")) && l.len() == 4 && l.as_bytes()[3].is_ascii_digit())
}
pub fn clean_name(n: &str) -> String {
    let s: String = n.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(W::MAX_NAME_LEN).collect();
    if s.is_empty() { "Wings".into() } else { s }
}
fn new_id() -> String { let mut b = [0u8; 6]; rand::thread_rng().fill_bytes(&mut b); hex::encode(b) }

#[derive(Clone)]
pub struct WingStore { dir: PathBuf }

impl WingStore {
    /// root = %APPDATA%\.crafterclient\cosmetics
    pub fn new(root: PathBuf) -> Self { Self { dir: root.join("wings") } }
    pub fn dir(&self) -> PathBuf { self.dir.clone() }
    fn index(&self) -> PathBuf { self.dir.join("library.json") }
    fn file(&self, name: &str) -> PathBuf { let mut p = self.dir.clone(); for s in name.split('/') { p.push(s); } p }

    fn read(&self) -> Library { fs::read(self.index()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    fn write(&self, d: &Library) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("library.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(d)?)?;
        fs::rename(tmp, self.index())?;
        Ok(())
    }

    /// Ordnername für neue Wings: der Name, von verbotenen Zeichen befreit und eindeutig (bei Doppelten „Name 2“, „Name 3“ …)
    fn new_folder(&self, name: &str, d: Option<&Library>) -> Result<String> {
        let strip = |s: &str| s.trim_end_matches(['.', ' ']).to_string();
        let cleaned: String = name.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && (*c as u32) >= 0x20).collect();
        let mut base = strip(cleaned.trim()).chars().take(40).collect::<String>();
        base = strip(base.trim());
        if base.is_empty() { base = "Wings".into(); } else if reserved(&base) { base.push('_'); }
        let taken: Vec<String> = d.map(|d| d.wings.iter().map(|w| w.folder().unwrap_or("").to_lowercase()).collect()).unwrap_or_default();
        let (mut n, mut out) = (1, base.clone());
        while taken.contains(&out.to_lowercase()) || self.dir.join(&out).exists() { n += 1; out = format!("{base} {n}"); }
        fs::create_dir_all(self.dir.join(&out))?;
        Ok(out)
    }

    /// Alte Einträge (Dateien direkt im wings-Ordner) in einen eigenen Ordner verschieben
    fn migrate(&self, d: &mut Library) -> bool {
        let mut changed = false;
        for i in 0..d.wings.len() {
            let w = d.wings[i].clone();
            if w.id.is_empty() || w.model.is_empty() || w.model.contains('/') { continue; }
            if !safe_file(&w.model, &[".json"]) || !safe_file(&w.texture, &[".png", ".webp"]) || !self.file(&w.model).exists() || !self.file(&w.texture).exists() { continue; }
            let res: Result<()> = (|| {
                let folder = self.new_folder(&w.name, Some(d))?;
                let ext = if w.texture.to_lowercase().ends_with(".webp") { "webp" } else { "png" };
                let plan: [(&str, Option<&String>, String); 5] = [
                    ("model", Some(&w.model), if w.format == "bedrock" { "model.geo.json".into() } else { "model.json".into() }),
                    ("texture", Some(&w.texture), format!("texture.{ext}")),
                    ("animation", w.animation.as_ref(), "animation.anim.json".into()),
                    ("descriptor", w.descriptor.as_ref(), "descriptor.gek.json".into()),
                    ("mcmeta", w.mcmeta.as_ref(), format!("texture.{ext}.mcmeta")),
                ];
                let mut moved: Vec<(&str, String)> = vec![];
                for (k, cur, nn) in plan {
                    let Some(cur) = cur else { continue };
                    if !safe_file(cur, &[".json", ".png", ".webp", ".mcmeta"]) { continue; }
                    let from = self.file(cur);
                    if !from.exists() { continue; }
                    fs::rename(&from, self.dir.join(&folder).join(&nn))?;
                    moved.push((k, format!("{folder}/{nn}")));
                }
                let e = &mut d.wings[i];
                for (k, v) in moved { match k { "model" => e.model = v, "texture" => e.texture = v, "animation" => e.animation = Some(v), "descriptor" => e.descriptor = Some(v), _ => e.mcmeta = Some(v) } }
                Ok(())
            })();
            if res.is_ok() { changed = true; } // sonst bleibt es wie es ist, nächster Versuch beim nächsten Start
        }
        changed
    }

    /// Wie WingStore._load(): Einträge ohne Dateien raus, Werte in den erlaubten Bereich, Auswahl prüfen
    fn load(&self) -> Library {
        let mut d = self.read();
        let mut changed = self.migrate(&mut d);
        let before = d.wings.len();
        d.wings.retain(|w| !w.id.is_empty() && safe_file(&w.model, &[".json"]) && safe_file(&w.texture, &[".png", ".webp"]) && self.file(&w.model).exists() && self.file(&w.texture).exists());
        if d.wings.len() != before { changed = true; }
        for w in &mut d.wings {
            let frames = w.frames.clamp(1, W::MAX_FRAMES);
            let ms = clamp_frame_ms(w.frame_ms as f64);
            if w.frames != frames || w.frame_ms != ms { w.frames = frames; w.frame_ms = ms; changed = true; }
            let fmt = if w.format == "bedrock" { "bedrock" } else { "java" };
            if w.format != fmt { w.format = fmt.into(); changed = true; }
            if w.animation.is_none() { if let Some(a) = w.anim_file.clone().filter(|a| safe_file(a, &[".json"])) { w.animation = Some(a); changed = true; } } // der Client schreibt „animFile“
            // optionale Dateien: fehlt die Datei, fällt der Eintrag weg
            for slot in [&mut w.animation, &mut w.descriptor, &mut w.mcmeta] {
                if let Some(f) = slot.as_ref() {
                    if !(safe_file(f, &[".json", ".mcmeta"]) && self.file(f).exists()) { *slot = None; changed = true; }
                }
            }
        }
        if let Some(sel) = &d.selected { if !d.wings.iter().any(|w| &w.id == sel) { d.selected = None; changed = true; } }
        if !self.index().exists() { changed = true; }
        if changed { let _ = self.write(&d); }
        d
    }

    pub fn list(&self) -> (Option<String>, Vec<WingEntry>) { let d = self.load(); (d.selected, d.wings) }

    /// Modell, Textur (Dateibytes) und Animation einer Wings laden und prüfen
    pub fn asset(&self, e: &WingEntry) -> Option<WingAsset> {
        let model = W::parse_model(&fs::read_to_string(self.file(&e.model)).ok()?).ok()?;
        let tex = fs::read(self.file(&e.texture)).ok()?;
        let anim = e.animation.as_ref().and_then(|a| fs::read(self.file(a)).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        Some(WingAsset { entry: e.clone(), model, tex, anim })
    }

    pub fn selected_asset(&self) -> Option<WingAsset> {
        let (sel, list) = self.list();
        let id = sel?;
        self.asset(list.iter().find(|w| w.id == id)?)
    }

    /// Prüft alle mitgegebenen Teile und gibt zurück, was die Oberfläche und der Speicher brauchen. Nicht übergebene Teile werden nicht geprüft.
    pub fn check(model: Option<&[u8]>, texture: Option<(&[u8], &str)>, mcmeta: Option<&str>, animation: Option<&[u8]>, descriptor: Option<&[u8]>) -> Result<Checked> {
        let mut out = Checked::default();
        if let Some(m) = model {
            if m.len() > W::MAX_MODEL_BYTES { bail!("Die Modell-Datei ist zu groß (max. 2 MB)."); }
            out.model = Some(W::parse_model(&String::from_utf8_lossy(m))?);
        }
        if let Some(t) = mcmeta.filter(|t| !t.is_empty()) { out.mc = W::parse_mcmeta(t)?; }
        if let Some((b, ext)) = texture {
            if b.len() > W::MAX_TEXTURE_BYTES { bail!("Die Textur ist zu groß (max. 16 MB)."); }
            let (w, h) = W::image_size(b, ext)?;
            out.tex = Some(W::texture_info(w, h, out.mc.as_ref())?);
        }
        let side = |b: &[u8], what: &str, label: &str| -> Result<Value> {
            if b.len() > W::MAX_SIDE_BYTES { bail!("Die {what} ist zu groß (max. 1 MB)."); }
            serde_json::from_str(String::from_utf8_lossy(b).trim_start_matches('\u{feff}')).map_err(|_| anyhow!("Die {what} ({label}) ist kein gültiges JSON."))
        };
        if let Some(a) = animation {
            let j = side(a, "Animationsdatei", ".anim.json")?;
            if !j.get("animations").map(|v| v.is_object()).unwrap_or(false) { bail!("In der Animationsdatei fehlt \"animations\"."); }
            out.anim = Some(j);
        }
        if let Some(d) = descriptor { out.desc = Some(side(d, "Beschreibungsdatei", ".gek.json")?); }
        Ok(out)
    }

    pub fn add(&self, n: NewWings) -> Result<String> {
        if n.model.is_empty() { bail!("Es fehlt die Modell-Datei (.json)."); }
        if n.texture.is_empty() { bail!("Es fehlt die Textur (.png oder .webp)."); }
        let ext = if n.texture_ext.eq_ignore_ascii_case("webp") { "webp" } else { "png" };
        let c = Self::check(Some(&n.model), Some((&n.texture, ext)), n.mcmeta.as_deref(), n.animation.as_deref(), n.descriptor.as_deref())?;
        let (model, tex) = (c.model.unwrap(), c.tex.unwrap());
        let mut d = self.load();
        let id = new_id();
        fs::create_dir_all(&self.dir)?;
        let name = clean_name(&n.name);
        let folder = self.new_folder(&name, Some(&d))?; // eigener Ordner je Wings
        let format = model.format();
        let mut e = WingEntry {
            id: id.clone(), name, format: format.into(),
            model: format!("{folder}/{}", if format == "bedrock" { "model.geo.json" } else { "model.json" }), texture: format!("{folder}/texture.{ext}"),
            width: tex.width, height: tex.height, frames: tex.frames,
            frame_ms: if tex.frames > 1 { match n.frame_ms { Some(ms) => clamp_frame_ms(ms as f64), None => c.mc.map(|m| m.frame_ms).or(model.frame_ms()).unwrap_or_else(|| auto_frame_ms(tex.frames)) } } else { DEFAULT_FRAME_MS },
            animation: None, anim_file: None, descriptor: None, mcmeta: None, extra: Map::new(),
        };
        fs::write(self.file(&e.model), &n.model)?;
        fs::write(self.file(&e.texture), &n.texture)?;
        if let Some(a) = &n.animation { let f = format!("{folder}/animation.anim.json"); fs::write(self.file(&f), a)?; e.animation = Some(f); }
        if let Some(a) = &n.descriptor { let f = format!("{folder}/descriptor.gek.json"); fs::write(self.file(&f), a)?; e.descriptor = Some(f); }
        if let Some(m) = n.mcmeta.as_deref().filter(|m| !m.is_empty()) { let f = format!("{folder}/texture.{ext}.mcmeta"); fs::write(self.file(&f), m)?; e.mcmeta = Some(f); }
        d.wings.push(e);
        if n.select { d.selected = Some(id.clone()); }
        self.write(&d)?;
        Ok(id)
    }

    fn rm(&self, name: &Option<String>) { if let Some(n) = name { let _ = fs::remove_file(self.file(n)); } }

    /// Ersetzt einzelne Teile (siehe `WingUpdate`)
    pub fn update(&self, id: &str, u: WingUpdate) -> Result<()> {
        let mut d = self.load();
        let w = d.wings.iter_mut().find(|x| x.id == id).ok_or_else(|| anyhow!("Diese Wings gibt es nicht (mehr)."))?;
        let folder = w.folder().map(String::from); // älterer Eintrag ohne Ordner: Namen wie bisher
        let nm = |flat: String, in_folder: &str| match &folder { Some(f) => format!("{f}/{in_folder}"), None => flat };
        let ext = match u.texture_ext.as_deref() { Some(e) if e.eq_ignore_ascii_case("webp") => "webp", Some(_) => "png", None => if w.texture.to_lowercase().ends_with(".webp") { "webp" } else { "png" } };
        let mc_new = u.mcmeta.is_some(); // None = unverändert
        let mc_text: Option<String> = match &u.mcmeta { Some(m) => m.clone(), None => w.mcmeta.as_ref().and_then(|f| fs::read_to_string(self.file(f)).ok()) };
        let c = Self::check(u.model.as_deref(), u.texture.as_deref().map(|b| (b, ext)), mc_text.as_deref(), u.animation.as_ref().and_then(|a| a.as_deref()), u.descriptor.as_ref().and_then(|a| a.as_deref()))?;
        if let (Some(bytes), Some(model)) = (&u.model, &c.model) {
            self.rm(&Some(w.model.clone()));
            w.format = model.format().into();
            w.model = nm(if model.is_bedrock() { format!("{id}.geo.json") } else { format!("{id}.json") }, if model.is_bedrock() { "model.geo.json" } else { "model.json" });
            fs::write(self.file(&w.model), bytes)?;
        }
        // Textur ersetzt oder neue .mcmeta (Bildgröße/Tempo könnten sich ändern)
        let mut tex = c.tex;
        if tex.is_none() && mc_new {
            let tb = fs::read(self.file(&w.texture))?;
            let (tw, th) = W::image_size(&tb, ext)?;
            tex = Some(W::texture_info(tw, th, c.mc.as_ref())?);
        }
        if let Some(b) = &u.texture {
            self.rm(&Some(w.texture.clone()));
            w.texture = nm(format!("{id}.{ext}"), &format!("texture.{ext}"));
            fs::write(self.file(&w.texture), b)?;
        }
        if let Some(t) = tex {
            w.width = t.width; w.height = t.height; w.frames = t.frames;
            if t.frames == 1 { w.frame_ms = DEFAULT_FRAME_MS; }
            else if u.frame_ms.is_none() { w.frame_ms = c.mc.map(|m| m.frame_ms).unwrap_or_else(|| auto_frame_ms(t.frames)); }
        }
        if let Some(m) = &u.mcmeta {
            self.rm(&w.mcmeta); w.mcmeta = None;
            if let Some(t) = m.as_deref().filter(|t| !t.is_empty()) { let f = nm(format!("{id}.{ext}.mcmeta"), &format!("texture.{ext}.mcmeta")); fs::write(self.file(&f), t)?; w.mcmeta = Some(f); }
        }
        if let Some(a) = &u.animation {
            self.rm(&w.animation); w.animation = None; w.anim_file = None;
            if let Some(b) = a { let f = nm(format!("{id}.anim.json"), "animation.anim.json"); fs::write(self.file(&f), b)?; w.animation = Some(f); }
        }
        if let Some(a) = &u.descriptor {
            self.rm(&w.descriptor); w.descriptor = None;
            if let Some(b) = a { let f = nm(format!("{id}.gek.json"), "descriptor.gek.json"); fs::write(self.file(&f), b)?; w.descriptor = Some(f); }
        }
        if let Some(ms) = u.frame_ms { if w.frames > 1 { w.frame_ms = clamp_frame_ms(ms as f64); } }
        if let Some(n) = &u.name {
            if n.trim().is_empty() { bail!("Der Name muss 1–{} Zeichen lang sein.", W::MAX_NAME_LEN); }
            w.name = clean_name(n);
        }
        self.write(&d)
    }

    /// Legt eine offizielle Wings an oder ersetzt sie. Schlägt das fehl, bleibt die alte erhalten.
    fn put_official(&self, id: &str, name: &str, category: &str, sha: &str, files: NewWings) -> Result<()> {
        let old = self.load();
        let selected = old.selected.clone();
        if let Some(w) = old.wings.iter().find(|w| w.id == id) {
            if w.extra.get("sha").and_then(Value::as_str) == Some(sha) {
                // Dateien unverändert: nur Name und Kategorie nachziehen
                let mut d = self.load();
                if let Some(w) = d.wings.iter_mut().find(|w| w.id == id) {
                    w.name = clean_name(name);
                    w.extra.insert("category".into(), category.into());
                }
                return self.write(&d);
            }
        }
        let tmp_id = self.add(files)?;
        self.remove(id)?;
        let mut d = self.load();
        if let Some(w) = d.wings.iter_mut().find(|w| w.id == tmp_id) {
            w.id = id.into();
            w.extra.insert("official".into(), true.into());
            w.extra.insert("category".into(), category.into());
            w.extra.insert("sha".into(), sha.into());
        }
        d.selected = selected; // Auswahl des Benutzers behalten
        self.write(&d)
    }

    pub fn select(&self, id: Option<&str>) -> Result<()> {
        let mut d = self.load();
        if let Some(i) = id { if !d.wings.iter().any(|w| w.id == i) { bail!("Diese Wings gibt es nicht (mehr)."); } }
        d.selected = id.map(String::from);
        self.write(&d)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut d = self.load();
        let Some(w) = d.wings.iter().find(|x| x.id == id).cloned() else { return Ok(()) };
        for f in [Some(&w.model), Some(&w.texture), w.animation.as_ref(), w.descriptor.as_ref(), w.mcmeta.as_ref(), w.anim_file.as_ref()].into_iter().flatten() {
            if safe_file(f, &[".json", ".png", ".webp", ".mcmeta"]) { let _ = fs::remove_file(self.file(f)); }
        }
        if let Some(f) = w.folder() { let _ = fs::remove_dir(self.dir.join(f)); } // nicht leer (eigene Dateien) oder schon weg: bleibt
        d.wings.retain(|x| x.id != id);
        if d.selected.as_deref() == Some(id) { d.selected = None; }
        self.write(&d)
    }
}

/// Offizielle Wings aus wings.json laden und eintragen (Fehler/offline: nichts passiert)
pub fn sync_official_from_web(store: &WingStore, url: &str) -> Result<()> {
    use crate::util::client;
    use sha2::{Digest, Sha256};
    use std::time::Duration;
    if !url.to_lowercase().starts_with("https://") { return Ok(()); }
    let host = url::Url::parse(url)?.host_str().unwrap_or("").to_string();
    let res = client().get(url).timeout(Duration::from_secs(8)).send()?;
    if !res.status().is_success() { return Ok(()); }
    let data: Value = res.json()?;
    let Some(list) = data.as_array().or_else(|| data["wings"].as_array()) else { return Ok(()) };

    // Dateien nur vom selben Server
    let get = |v: &Value, max: usize| -> Option<Vec<u8>> {
        let u = url::Url::parse(v.as_str()?).ok()?;
        if u.scheme() != "https" || u.host_str() != Some(&host) { return None; }
        let r = client().get(u).timeout(Duration::from_secs(20)).send().ok()?;
        if !r.status().is_success() { return None; }
        let b = r.bytes().ok()?;
        (b.len() <= max).then(|| b.to_vec())
    };

    let mut keep: Vec<String> = vec![];
    for c in list.iter().take(40) {
        let Some(oid) = c["id"].as_str().filter(|i| !i.is_empty() && i.len() <= 40 && i.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')) else { continue };
        let id = format!("official-{oid}");
        keep.push(id.clone()); // auch bei Ladefehlern: vorhandene Version nicht löschen
        let name = c["name"].as_str().unwrap_or(oid);
        let category = match c["category"].as_str() { Some("creator" | "creators") => "creators", _ => "crafterclient" };
        let (Some(model), Some(texture)) = (get(&c["model"], W::MAX_MODEL_BYTES), get(&c["texture"], W::MAX_TEXTURE_BYTES)) else { continue };
        let animation = if c["animation"].is_string() { match get(&c["animation"], W::MAX_SIDE_BYTES) { Some(a) => Some(a), None => continue } } else { None };
        let mcmeta = if c["mcmeta"].is_string() { match get(&c["mcmeta"], W::MAX_SIDE_BYTES) { Some(m) => Some(String::from_utf8_lossy(&m).into_owned()), None => continue } } else { None };
        let frame_ms = c["frameMs"].as_u64().map(|m| m as u32);

        let mut h = Sha256::new();
        for part in [&model[..], &texture[..], animation.as_deref().unwrap_or_default(), mcmeta.as_deref().unwrap_or("").as_bytes()] {
            h.update((part.len() as u64).to_le_bytes());
            h.update(part);
        }
        h.update(frame_ms.unwrap_or(0).to_le_bytes());
        let sha = hex::encode(h.finalize());

        let texture_ext = if c["texture"].as_str().unwrap_or("").to_lowercase().ends_with(".webp") { "webp" } else { "png" };
        let files = NewWings { name: name.into(), model, texture, texture_ext: texture_ext.into(), mcmeta, animation, frame_ms, descriptor: None, select: false };
        let _ = store.put_official(&id, name, category, &sha, files); // fehlerhafte Einträge überspringen
    }

    // aus der wings.json entfernte Wings löschen
    for w in store.list().1 {
        if w.official() && !keep.contains(&w.id) { store.remove(&w.id)?; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = include_str!("../test-data/engel.json");
    const TEX: &[u8] = include_bytes!("../test-data/engel.png");

    fn tmp() -> PathBuf { std::env::temp_dir().join(format!("cl-wings-{}", new_id())) }

    #[test]
    fn file_names() {
        assert!(safe_file("Blue Wings/model.geo.json", &[".json"]));
        assert!(safe_file("a.json", &[".json"]));
        assert!(!safe_file("../x.json", &[".json"]) && !safe_file("a/b/c.json", &[".json"]) && !safe_file("a\\b.json", &[".json"]));
        assert!(!safe_file("a/b.exe", &[".json"]) && !safe_file("a:b/c.json", &[".json"]) && !safe_file("a /c.json", &[".json"]));
    }

    #[test]
    fn roundtrip_folder_and_cleanup() {
        let dir = tmp();
        let s = WingStore::new(dir.clone());
        let id = s.add(NewWings { name: "Engel".into(), model: MODEL.as_bytes().to_vec(), texture: TEX.to_vec(), texture_ext: "png".into(), select: true, ..Default::default() }).unwrap();
        let id2 = s.add(NewWings { name: "Engel".into(), model: MODEL.as_bytes().to_vec(), texture: TEX.to_vec(), texture_ext: "png".into(), ..Default::default() }).unwrap();
        let (sel, list) = s.list();
        assert_eq!(sel.as_deref(), Some(id.as_str()));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].model, "Engel/model.json");
        assert_eq!(list[1].model, "Engel 2/model.json"); // Doppelter Name: nummerierter Ordner
        assert_eq!((list[0].width, list[0].height, list[0].frames, list[0].format.as_str()), (64, 32, 1, "java"));
        assert!(dir.join("wings/Engel/texture.png").exists());
        assert!(s.asset(&list[0]).is_some());
        s.update(&id, WingUpdate { name: Some("Neu".into()), ..Default::default() }).unwrap();
        assert_eq!(s.list().1[0].name, "Neu");
        s.select(None).unwrap();
        assert!(s.list().0.is_none());
        assert!(s.select(Some("nope")).is_err());
        s.remove(&id2).unwrap();
        assert!(!dir.join("wings/Engel 2").exists());
        // ein anderer Schreiber (Client) legt „animFile“ an und fügt ein unbekanntes Feld hinzu: bleibt erhalten
        let idx = dir.join("wings/library.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&idx).unwrap()).unwrap();
        v["wings"][0]["clientOnly"] = serde_json::json!(42);
        fs::write(&idx, serde_json::to_vec(&v).unwrap()).unwrap();
        s.update(&id, WingUpdate { name: Some("Nochmal".into()), ..Default::default() }).unwrap();
        let v: Value = serde_json::from_slice(&fs::read(&idx).unwrap()).unwrap();
        assert_eq!(v["wings"][0]["clientOnly"], 42);
        assert_eq!(v["wings"][0]["frameMs"], 100);
        s.remove(&id).unwrap();
        assert!(s.list().1.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn old_flat_entries_are_moved_into_a_folder() {
        let dir = tmp();
        let w = dir.join("wings");
        fs::create_dir_all(&w).unwrap();
        fs::write(w.join("abc123abc123.json"), MODEL).unwrap();
        fs::write(w.join("abc123abc123.png"), TEX).unwrap();
        fs::write(w.join("library.json"), r#"{"selected":"abc123abc123","wings":[{"id":"abc123abc123","name":"Alt","model":"abc123abc123.json","texture":"abc123abc123.png","width":64,"height":32,"frames":1,"frameMs":100}]}"#).unwrap();
        let s = WingStore::new(dir.clone());
        let (sel, list) = s.list();
        assert_eq!(sel.as_deref(), Some("abc123abc123"));
        assert_eq!(list[0].model, "Alt/model.json");
        assert!(w.join("Alt/model.json").exists() && w.join("Alt/texture.png").exists() && !w.join("abc123abc123.json").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn broken_input_is_rejected_with_a_reason() {
        let s = WingStore::new(tmp());
        let bad = |m: &[u8], t: &[u8]| s.add(NewWings { name: "x".into(), model: m.to_vec(), texture: t.to_vec(), texture_ext: "png".into(), ..Default::default() }).unwrap_err().to_string();
        assert!(bad(b"{}", TEX).contains("elements"));
        assert!(bad(MODEL.as_bytes(), b"kein png").contains("PNG"));
        assert!(s.add(NewWings::default()).is_err());
        let anim = s.add(NewWings { name: "x".into(), model: MODEL.as_bytes().to_vec(), texture: TEX.to_vec(), texture_ext: "png".into(), animation: Some(b"{\"a\":1}".to_vec()), ..Default::default() });
        assert!(anim.unwrap_err().to_string().contains("animations"));
    }
}
