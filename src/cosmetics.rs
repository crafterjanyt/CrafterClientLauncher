//! Cosmetics: Cape-Bibliothek, die sich Launcher und CrafterClient teilen (entspricht src/launcher/cosmetics.js + src/caperules.js).
//!   %APPDATA%\.crafterclient\cosmetics\capes\library.json  +  <id>.png pro Cape (animiert: PNG-Streifen, Bilder untereinander)
//! Launcher und Client dürfen beide schreiben: bei jeder Aktion neu lesen, atomar schreiben, unbekannte Felder bleiben erhalten.
use anyhow::{anyhow, bail, Result};
use image::AnimationDecoder;
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

// ---------- Regeln (identisch zu CapeRules im CrafterClient) ----------
pub const MAX_FRAMES: u32 = 60;
pub const MAX_STATIC_W: u32 = 2048;
pub const MAX_ANIM_PIXELS: u64 = 15_728_640;
pub const MIN_FRAME_MS: u32 = 20;
pub const MAX_FRAME_MS: u32 = 1000;
pub const DEFAULT_FRAME_MS: u32 = 100;
pub const MAX_FILE_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_NAME_LEN: usize = 40;

pub fn clamp_frame_ms(ms: f64) -> u32 { if ms.is_finite() && ms > 0.0 { (ms.round() as u32).clamp(MIN_FRAME_MS, MAX_FRAME_MS) } else { DEFAULT_FRAME_MS } }
pub fn fps(ms: u32) -> u32 { (1000.0 / ms.max(1) as f64).round().max(1.0) as u32 }
/// Start-Tempo für Streifen ohne Zeitangabe: ein Durchlauf dauert etwa 1 Sekunde
pub fn auto_frame_ms(frames: u32) -> u32 { if frames > 1 { clamp_frame_ms(1000.0 / frames as f64) } else { DEFAULT_FRAME_MS } }
/// Ein Schritt schneller/langsamer in ganzen FPS (dir = +1/−1)
pub fn step_frame_ms(ms: u32, dir: i32) -> u32 {
    let old = clamp_frame_ms(ms as f64);
    let n = (fps(old) as i32 + if dir > 0 { 1 } else { -1 }).clamp(1, (1000 / MIN_FRAME_MS) as i32) as f64;
    let mut next = clamp_frame_ms(1000.0 / n);
    if dir > 0 && next >= old { next = old.saturating_sub(1); }
    if dir < 0 && next <= old { next = old + 1; }
    clamp_frame_ms(next as f64)
}
pub fn tier_label(w: u32) -> &'static str { let k = w / 64; if k <= 1 { "Standard" } else if k <= 4 { "Mittel" } else { "HD" } }
pub fn clean_name(n: &str) -> String {
    let s: String = n.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(MAX_NAME_LEN).collect();
    if s.is_empty() { "Cape".into() } else { s }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meta { pub width: u32, pub height: u32, pub frames: u32 }

/// Prüft Breite und Gesamthöhe eines Streifens (bzw. eines GIFs: Bildgröße + Anzahl)
pub fn check(width: u32, total_h: u32, frames: Option<u32>) -> Result<Meta> {
    let w = width;
    let fh = w / 2;
    if w < 64 || w % 64 != 0 { bail!("Ungültige Breite ({w} px). Die Breite muss ein Vielfaches von 64 sein (64, 128, 256 …)."); }
    let n = frames.unwrap_or(total_h / fh);
    let bad = match frames { None => total_h % fh != 0 || n < 1, Some(_) => total_h != fh };
    if bad {
        bail!(if frames.is_none() {
            format!("Ungültige Höhe ({total_h} px). Bei {w} px Breite muss jedes Bild {fh} px hoch sein; Animationen werden Bild für Bild untereinander gestapelt ({fh}, {} … px).", fh * 2)
        } else { format!("Ungültige Bildgröße ({w}×{total_h}). Bei {w} px Breite muss jedes Bild {fh} px hoch sein.") });
    }
    if n > MAX_FRAMES { bail!("Zu viele Bilder ({n}). Maximal {MAX_FRAMES}."); }
    if n == 1 && w > MAX_STATIC_W { bail!("Zu groß ({w} px). Maximal {MAX_STATIC_W}×{}.", MAX_STATIC_W / 2); }
    if n > 1 && (w as u64) * (fh as u64) * (n as u64) > MAX_ANIM_PIXELS {
        let most = (MAX_ANIM_PIXELS / (w as u64 * fh as u64)).max(1);
        bail!("Animation zu groß: bei {w}×{fh} sind höchstens {most} Bilder erlaubt ({n} sind es).");
    }
    Ok(Meta { width: w, height: fh, frames: n })
}

fn png_size(b: &[u8]) -> Result<(u32, u32)> {
    if b.len() < 24 || b[..8] != [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a] { bail!("Das ist keine gültige PNG-Datei."); }
    Ok((u32::from_be_bytes([b[16], b[17], b[18], b[19]]), u32::from_be_bytes([b[20], b[21], b[22], b[23]])))
}

pub fn check_strip(png: &[u8]) -> Result<Meta> {
    if png.len() > MAX_FILE_BYTES { bail!("Die Datei ist zu groß (max. 48 MB)."); }
    let (w, h) = png_size(png)?;
    check(w, h, None)
}

// ---------- Datei -> PNG-Streifen ----------
pub struct Converted { pub png: Vec<u8>, pub frame_ms: Option<u32>, pub from_gif: bool, pub converted: bool }

fn encode_png(img: &image::RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// Setzt Bilder (alle gleich groß) zu einem Streifen untereinander zusammen
fn stack(frames: &[image::RgbaImage]) -> image::RgbaImage {
    let (w, h) = frames[0].dimensions();
    let mut strip = image::RgbaImage::new(w, h * frames.len() as u32);
    for (i, f) in frames.iter().enumerate() { image::imageops::replace(&mut strip, f, 0, (i as u32 * h) as i64); }
    strip
}

fn from_frames(frames: Vec<image::Frame>, from_gif: bool) -> Result<Converted> {
    if frames.is_empty() { bail!("Die Datei enthält keine Bilder."); }
    let (w, h) = frames[0].buffer().dimensions();
    if frames.iter().any(|f| f.buffer().dimensions() != (w, h)) { bail!("Die Bilder der Animation sind unterschiedlich groß."); }
    check(w, h, Some(frames.len() as u32))?;
    // Zeit pro Bild: Mittelwert der Angaben der Datei
    let total: f64 = frames.iter().map(|f| { let (n, d) = f.delay().numer_denom_ms(); n as f64 / d.max(1) as f64 }).sum();
    let ms = if frames.len() > 1 && total > 0.0 { Some(clamp_frame_ms(total / frames.len() as f64)) } else { None };
    let bufs: Vec<image::RgbaImage> = frames.iter().map(|f| f.buffer().clone()).collect();
    Ok(Converted { png: encode_png(&stack(&bufs))?, frame_ms: ms, from_gif, converted: !from_gif })
}

/// Minecraft-Animationsangaben (.mcmeta): frametime (Ticks, 1 Tick = 50 ms), Bildgröße (width/height)
fn parse_mcmeta(text: &str) -> Option<(Option<u32>, Option<u32>, Option<u32>)> {
    let v: Value = serde_json::from_str(text).ok()?;
    let a = &v["animation"];
    Some((a["frametime"].as_u64().map(|t| (t * 50) as u32), a["width"].as_u64().map(|x| x as u32), a["height"].as_u64().map(|x| x as u32)))
}

/// Cape-Datei (PNG, GIF oder WebP, optional .mcmeta) in einen PNG-Streifen nach den Regeln des Clients umwandeln.
pub fn convert_upload(bytes: &[u8], mcmeta: Option<&str>) -> Result<Converted> {
    if bytes.len() > MAX_FILE_BYTES { bail!("Die Datei ist zu groß (max. 48 MB)."); }
    let fmt = image::guess_format(bytes).map_err(|_| anyhow!("Bitte eine Bilddatei wählen (PNG, GIF oder WebP)."))?;
    match fmt {
        image::ImageFormat::Gif => {
            let dec = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))?;
            from_frames(dec.into_frames().collect_frames()?, true)
        }
        image::ImageFormat::WebP => {
            let dec = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))?;
            if dec.has_animation() { return from_frames(dec.into_frames().collect_frames()?, false); }
            strip_from_image(&image::load_from_memory(bytes)?.to_rgba8(), mcmeta, true)
        }
        image::ImageFormat::Png => {
            let (w, h) = png_size(bytes)?;
            // normaler Streifen ohne mcmeta: unverändert übernehmen
            if mcmeta.and_then(parse_mcmeta).is_none() { check(w, h, None)?; return Ok(Converted { png: bytes.to_vec(), frame_ms: None, from_gif: false, converted: false }); }
            strip_from_image(&image::load_from_memory(bytes)?.to_rgba8(), mcmeta, false)
        }
        _ => bail!("Bitte eine Bilddatei wählen (PNG, GIF oder WebP)."),
    }
}

/// Einzelbild/Streifen (WebP oder PNG mit .mcmeta): Bilder nach den Minecraft-Angaben zuschneiden
fn strip_from_image(img: &image::RgbaImage, mcmeta: Option<&str>, always_encode: bool) -> Result<Converted> {
    let (w, h) = img.dimensions();
    let meta = mcmeta.and_then(parse_mcmeta);
    let Some((ft, mw, mh)) = meta else {
        if is_cape_region(w, h) {
            let cw = cape_canvas_width(w, 1);
            return Ok(Converted { png: encode_png(&cape_on_canvas(img, cw))?, frame_ms: None, from_gif: false, converted: true });
        }
        check(w, h, None)?;
        return Ok(Converted { png: encode_png(img)?, frame_ms: None, from_gif: false, converted: always_encode });
    };
    // Bildgröße laut .mcmeta (sonst quadratisch in Breite); jedes Bild: oben links Breite × Breite/2 ist die Cape
    let (fw, fh) = (mw.unwrap_or(w), mh.unwrap_or(mw.unwrap_or(w)));
    if fw == 0 || fh == 0 || fw > w || h % fh != 0 { bail!("Die .mcmeta passt nicht zum Bild ({w}×{h}, Bildgröße {fw}×{fh})."); }
    let n = h / fh;
    // Nur der Cape-Bereich (22×17 Einheiten, z. B. 704×544): auf das 64×32-Layout setzen, sonst fehlt der untere Teil der Cape
    if is_cape_region(fw, fh) {
        let cw = cape_canvas_width(fw, n);
        let frames: Vec<image::RgbaImage> = (0..n).map(|i| cape_on_canvas(&image::imageops::crop_imm(img, 0, i * fh, fw, fh).to_image(), cw)).collect();
        check(cw, cw / 2, Some(1)).and_then(|_| check(cw, (cw / 2) * n, None))?;
        return Ok(Converted { png: encode_png(&stack(&frames))?, frame_ms: ft.map(|t| clamp_frame_ms(t as f64)), from_gif: false, converted: true });
    }
    let mut frames = vec![];
    for i in 0..n { frames.push(image::imageops::crop_imm(img, 0, i * fh, fw, fw / 2).to_image()); }
    check(fw, fw / 2, Some(1)).and_then(|_| check(fw, (fw / 2) * n, None))?;
    Ok(Converted { png: encode_png(&stack(&frames))?, frame_ms: ft.map(|t| clamp_frame_ms(t as f64)), from_gif: false, converted: true })
}

/// Bild ist nur der Cape-Bereich des Layouts (22×17 Einheiten, z. B. 704×544 bei 32 px pro Einheit)
fn is_cape_region(w: u32, h: u32) -> bool { w >= 22 && w % 22 == 0 && h == w / 22 * 17 }

/// Breite der fertigen 64×32-Fläche: so groß wie möglich (Vielfaches von 64), aber innerhalb der Limits für `n` Bilder
fn cape_canvas_width(region_w: u32, n: u32) -> u32 {
    let want = (region_w / 22 * 64).clamp(64, MAX_STATIC_W);
    let mut w = want / 64 * 64;
    while w > 64 && n > 1 && (w as u64) * (w as u64 / 2) * (n as u64) > MAX_ANIM_PIXELS { w -= 64; }
    w
}

/// Cape-Bereich (22×17) oben links auf eine leere 64×32-Fläche der Breite `cw` setzen (bei Bedarf skaliert)
fn cape_on_canvas(region: &image::RgbaImage, cw: u32) -> image::RgbaImage {
    let u = cw / 64;
    let (rw, rh) = (22 * u, 17 * u);
    let mut canvas = image::RgbaImage::new(cw, cw / 2);
    if region.dimensions() == (rw, rh) { image::imageops::replace(&mut canvas, region, 0, 0); }
    else { image::imageops::replace(&mut canvas, &image::imageops::resize(region, rw, rh, image::imageops::FilterType::Lanczos3), 0, 0); }
    canvas
}

// ---------- Bibliothek ----------
fn one() -> u32 { 1 }
fn def_ms() -> u32 { DEFAULT_FRAME_MS }
fn is_false(b: &bool) -> bool { !*b }

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CapeEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub file: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default = "one")]
    pub frames: u32,
    #[serde(default = "def_ms")]
    pub frame_ms: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub official: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Library {
    #[serde(default)]
    selected: Option<String>,
    #[serde(default)]
    capes: Vec<CapeEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Clone)]
pub struct CapeLibrary { root: PathBuf }

fn safe_file(f: &str) -> bool { Regex::new(r"(?i)^[A-Za-z0-9._ -]+\.(png|gif)$").unwrap().is_match(f) }
fn new_id() -> String { let mut b = [0u8; 6]; rand::thread_rng().fill_bytes(&mut b); hex::encode(b) }

impl CapeLibrary {
    pub fn new(root: PathBuf) -> Self { Self { root } }
    pub fn dir(&self) -> PathBuf { self.root.join("capes") }
    fn index(&self) -> PathBuf { self.dir().join("library.json") }
    fn path(&self, e: &CapeEntry) -> PathBuf { self.dir().join(&e.file) }

    fn read(&self) -> Library { fs::read(self.index()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    fn write(&self, d: &Library) -> Result<()> {
        fs::create_dir_all(self.dir())?;
        let tmp = self.dir().join("library.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(d)?)?;
        fs::rename(tmp, self.index())?;
        Ok(())
    }

    /// Wie CapeLibrary.load() im Client: kaputte Einträge raus, Werte in den erlaubten Bereich
    fn sync(&self, d: &mut Library) -> bool {
        let mut changed = false;
        for f in ["capes", "pets", "wings", "head"] { let _ = fs::create_dir_all(self.root.join(f)); }
        let before = d.capes.len();
        d.capes.retain(|c| !c.id.is_empty() && safe_file(&c.file) && self.path(c).exists());
        if d.capes.len() != before { changed = true; }
        for c in &mut d.capes {
            let frames = c.frames.clamp(1, MAX_FRAMES);
            let ms = clamp_frame_ms(c.frame_ms as f64);
            let name = clean_name(&c.name);
            if c.frames != frames || c.frame_ms != ms || c.name != name { c.frames = frames; c.frame_ms = ms; c.name = name; changed = true; }
        }
        if let Some(sel) = &d.selected { if !d.capes.iter().any(|c| &c.id == sel) { d.selected = None; changed = true; } }
        changed
    }

    fn load(&self) -> Library { let mut d = self.read(); if self.sync(&mut d) { let _ = self.write(&d); } d }

    pub fn list(&self) -> (Option<String>, Vec<CapeEntry>) { let d = self.load(); (d.selected, d.capes) }
    pub fn read_png(&self, e: &CapeEntry) -> Option<Vec<u8>> { fs::read(self.path(e)).ok() }

    pub fn add(&self, name: &str, png: &[u8], frame_ms: Option<u32>, select: bool) -> Result<String> {
        let meta = check_strip(png)?;
        let mut d = self.load();
        let id = new_id();
        let e = CapeEntry {
            id: id.clone(), name: clean_name(name), file: format!("{id}.png"), width: meta.width, height: meta.height, frames: meta.frames,
            frame_ms: if meta.frames > 1 { frame_ms.map(|m| clamp_frame_ms(m as f64)).unwrap_or_else(|| auto_frame_ms(meta.frames)) } else { DEFAULT_FRAME_MS },
            official: false, sha: String::new(), category: None, extra: Map::new(),
        };
        fs::create_dir_all(self.dir())?;
        fs::write(self.path(&e), png)?;
        d.capes.push(e);
        if select { d.selected = Some(id.clone()); }
        self.write(&d)?;
        Ok(id)
    }

    pub fn select(&self, id: Option<&str>) -> Result<()> {
        let mut d = self.load();
        if let Some(i) = id { if !d.capes.iter().any(|c| c.id == i) { bail!("Diese Cape gibt es nicht (mehr)."); } }
        d.selected = id.map(String::from);
        self.write(&d)
    }

    pub fn update(&self, id: &str, name: Option<&str>, png: Option<&[u8]>, frame_ms: Option<u32>) -> Result<()> {
        let mut d = self.load();
        let c = d.capes.iter_mut().find(|c| c.id == id).ok_or_else(|| anyhow!("Diese Cape gibt es nicht (mehr)."))?;
        if c.official && (png.is_some() || name.map(|n| clean_name(n) != c.name).unwrap_or(false)) { bail!("Offizielle Capes kann man nicht ändern (nur das Tempo)."); }
        if let Some(b) = png {
            let m = check_strip(b)?;
            fs::write(self.dir().join(&c.file), b)?;
            c.width = m.width; c.height = m.height; c.frames = m.frames;
            if m.frames == 1 { c.frame_ms = DEFAULT_FRAME_MS; }
        }
        if let Some(ms) = frame_ms { if c.frames > 1 { c.frame_ms = clamp_frame_ms(ms as f64); } }
        if let Some(n) = name {
            if n.trim().is_empty() { bail!("Der Name muss 1–{MAX_NAME_LEN} Zeichen lang sein."); }
            c.name = clean_name(n);
        }
        self.write(&d)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut d = self.load();
        let Some(c) = d.capes.iter().find(|c| c.id == id).cloned() else { return Ok(()) };
        if c.official { bail!("Offizielle Capes kann man nicht löschen."); }
        let _ = fs::remove_file(self.path(&c));
        d.capes.retain(|c| c.id != id);
        if d.selected.as_deref() == Some(id) { d.selected = None; }
        self.write(&d)
    }

    /// Offizielle Capes übernehmen. items: (id, Name, PNG, frameMs, Kategorie); all_ids: alle IDs der capes.json
    pub fn sync_official(&self, items: &[(String, String, Vec<u8>, Option<u32>, String)], all_ids: &[String]) -> Result<bool> {
        let mut d = self.load();
        let mut changed = false;
        let keep: Vec<String> = all_ids.iter().map(|i| format!("official-{i}")).collect();
        for (oid, name, png, ms, cat) in items {
            let Ok(meta) = check_strip(png) else { continue };
            let id = format!("official-{oid}");
            let sha = hex::encode(Sha256::digest(png));
            let name = clean_name(name);
            let category = match cat.as_str() { "creators" => "creators", "vanilla" => "vanilla", _ => "crafterclient" };
            let idx = match d.capes.iter().position(|c| c.id == id) {
                Some(i) => i,
                None => {
                    d.capes.push(CapeEntry { id: id.clone(), name: name.clone(), file: format!("{id}.png"), width: 0, height: 0, frames: 1, frame_ms: DEFAULT_FRAME_MS, official: true, sha: String::new(), category: None, extra: Map::new() });
                    changed = true;
                    d.capes.len() - 1
                }
            };
            let c = &mut d.capes[idx];
            if c.sha != sha || !self.dir().join(&c.file).exists() {
                fs::create_dir_all(self.dir())?;
                fs::write(self.dir().join(&c.file), png)?;
                c.sha = sha; c.width = meta.width; c.height = meta.height; c.frames = meta.frames;
                c.frame_ms = if meta.frames > 1 { ms.map(|m| clamp_frame_ms(m as f64)).unwrap_or_else(|| auto_frame_ms(meta.frames)) } else { DEFAULT_FRAME_MS };
                changed = true;
            }
            if c.name != name || !c.official || c.category.as_deref() != Some(category) { c.name = name; c.official = true; c.category = Some(category.into()); changed = true; }
        }
        // verschwundene offizielle Capes entfernen
        for c in d.capes.clone() {
            if c.official && !keep.contains(&c.id) {
                let _ = fs::remove_file(self.path(&c));
                d.capes.retain(|x| x.id != c.id);
                if d.selected.as_deref() == Some(&c.id) { d.selected = None; }
                changed = true;
            }
        }
        if changed { self.write(&d)?; }
        Ok(changed)
    }
}

/// Offizielle Capes aus capes.json laden und eintragen (Fehler/offline: nichts passiert)
pub fn sync_official_from_web(lib: &CapeLibrary, url: &str) -> Result<()> {
    use crate::util::client;
    use std::time::Duration;
    if !url.to_lowercase().starts_with("https://") { return Ok(()); }
    let host = url::Url::parse(url)?.host_str().unwrap_or("").to_string();
    let get = |u: &str, secs: u64| client().get(u).timeout(Duration::from_secs(secs)).send();
    let res = get(url, 8)?;
    if !res.status().is_success() { return Ok(()); }
    let data: Value = res.json()?;
    let list = if data.is_array() { data.as_array().cloned() } else { data["capes"].as_array().cloned() }.unwrap_or_default();
    let id_ok = Regex::new(r"^[a-z0-9-]{1,40}$").unwrap();
    let valid: Vec<&Value> = list.iter().take(40).filter(|c| c["id"].as_str().map(|i| id_ok.is_match(i)).unwrap_or(false) && c["file"].is_string()).collect();
    let mut items = vec![];
    for c in &valid {
        let Ok(u) = url::Url::parse(c["file"].as_str().unwrap_or("")) else { continue };
        if u.scheme() != "https" || u.host_str() != Some(&host) { continue; } // Bilder nur vom selben Server
        let Ok(r) = get(u.as_str(), 20) else { continue };
        if !r.status().is_success() { continue; }
        let Ok(b) = r.bytes() else { continue };
        if b.len() > MAX_FILE_BYTES { continue; }
        let Ok(conv) = convert_upload(&b, None) else { continue };
        let id = c["id"].as_str().unwrap().to_string();
        items.push((id.clone(), c["name"].as_str().unwrap_or(&id).to_string(), conv.png, c["frameMs"].as_f64().map(|m| clamp_frame_ms(m)).or(conv.frame_ms), c["category"].as_str().unwrap_or("crafterclient").to_string()));
    }
    let all: Vec<String> = valid.iter().filter_map(|c| c["id"].as_str().map(String::from)).collect();
    lib.sync_official(&items, &all)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_strip(w: u32, frames: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, w / 2 * frames, image::Rgba([200, 30, 30, 255]));
        encode_png(&img).unwrap()
    }

    #[test]
    fn cape_region_22x17_wird_auf_64x32_gesetzt() {
        // 30 Bilder à 704×544 (nur Cape-Bereich) + .mcmeta -> 1024×512 pro Bild, nichts abgeschnitten
        let img = image::RgbaImage::from_pixel(704, 544 * 30, image::Rgba([255, 200, 0, 255]));
        let c = strip_from_image(&img, Some(r#"{"animation":{"frametime":1,"width":704,"height":544}}"#), true).unwrap();
        let out = image::load_from_memory(&c.png).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (1024, 512 * 30));
        assert_eq!(c.frame_ms, Some(50));
        // unterste Zeile der Cape (y = 17 Einheiten = 272 px) ist gefüllt, darunter bleibt es leer
        assert_eq!(out.get_pixel(10, 271)[3], 255);
        assert_eq!(out.get_pixel(10, 272)[3], 0);
        assert_eq!(out.get_pixel(351, 0)[3], 255);
        assert_eq!(out.get_pixel(352, 0)[3], 0);
    }

    #[test]
    fn rules() {
        assert_eq!(check(64, 32, None).unwrap(), Meta { width: 64, height: 32, frames: 1 });
        assert_eq!(check(128, 64 * 5, None).unwrap().frames, 5);
        assert!(check(100, 50, None).is_err()); // Breite kein Vielfaches von 64
        assert!(check(64, 33, None).is_err()); // Höhe passt nicht
        assert!(check(64, 32 * 61, None).is_err()); // zu viele Bilder
        assert!(check(4096, 2048, None).is_err()); // Standbild zu groß
        assert!(check(1024, 512 * 31, None).is_err()); // Animation über dem Pixelbudget
        assert_eq!(auto_frame_ms(24), 42);
        assert_eq!(auto_frame_ms(60), 20);
        assert_eq!(fps(100), 10);
        assert!(step_frame_ms(100, 1) < 100 && step_frame_ms(100, -1) > 100);
        assert_eq!(tier_label(64), "Standard");
        assert_eq!(tier_label(256), "Mittel");
        assert_eq!(tier_label(512), "HD");
    }

    #[test]
    fn gif_becomes_strip() {
        let mut buf = vec![];
        {
            let mut enc = image::codecs::gif::GifEncoder::new(&mut buf);
            for c in [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
                let f = image::Frame::from_parts(image::RgbaImage::from_pixel(64, 32, image::Rgba(c)), 0, 0, image::Delay::from_numer_denom_ms(80, 1));
                enc.encode_frame(f).unwrap();
            }
        }
        let c = convert_upload(&buf, None).unwrap();
        assert!(c.from_gif);
        assert_eq!(c.frame_ms, Some(80));
        let m = check_strip(&c.png).unwrap();
        assert_eq!((m.width, m.height, m.frames), (64, 32, 3));
        // falsche GIF-Größe wird erklärt
        let mut bad = vec![];
        { let mut enc = image::codecs::gif::GifEncoder::new(&mut bad); enc.encode_frame(image::Frame::new(image::RgbaImage::new(64, 40))).unwrap(); }
        assert!(convert_upload(&bad, None).is_err());
    }

    #[test]
    fn library_roundtrip_and_official() {
        let dir = std::env::temp_dir().join(format!("cl-cos-{}", new_id()));
        let lib = CapeLibrary::new(dir.clone());
        let id = lib.add("  Meine Cape mit sehr langem Namen über 24 Zeichen ", &png_strip(64, 4), None, true).unwrap();
        let (sel, list) = lib.list();
        assert_eq!(sel.as_deref(), Some(id.as_str()));
        assert_eq!(list[0].frames, 4);
        assert_eq!(list[0].frame_ms, 250);
        assert_eq!(list[0].name.chars().count(), 24);
        lib.update(&id, Some("Neu"), None, Some(60)).unwrap();
        assert_eq!(lib.list().1[0].frame_ms, 60);
        // offizielle Cape: nicht änderbar/löschbar, aber Tempo ja
        lib.sync_official(&[("blau".into(), "Blau".into(), png_strip(64, 1), None, "crafterclient".into())], &["blau".into()]).unwrap();
        let off = lib.list().1.into_iter().find(|c| c.official).unwrap();
        assert!(lib.update(&off.id, Some("X"), None, None).is_err());
        assert!(lib.remove(&off.id).is_err());
        // aus der capes.json verschwunden -> weg
        lib.sync_official(&[], &[]).unwrap();
        assert!(!lib.list().1.iter().any(|c| c.official));
        lib.remove(&id).unwrap();
        assert!(lib.list().0.is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
