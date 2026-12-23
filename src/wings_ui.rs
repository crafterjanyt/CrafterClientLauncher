//! Cosmetics > WINGS: Bibliothek (Karten, Auswahl), Vorschau an der Figur, Hochladen/Bearbeiten (entspricht dem Wings-Teil von src/cosmetics.js).
//! Untermodul von `app`; Daten und Regeln stehen in `wings.rs` und `wingmodel.rs`.
use super::cosmetics_ui::{badge_check, dashed, frame_at, until_next_frame};
use super::*;
use crate::cosmetics as C;
use crate::skin3d::{self, SkinTex, Viewer};
use crate::wingmodel::{self as W, TexInfo, WingModel};
use crate::wings::{NewWings, WingAsset, WingEntry, WingUpdate};
use serde_json::Value;
use std::path::PathBuf;

/// Größe der Kartenbilder in Pixeln (wird in der Karte eingepasst)
const THUMB: (usize, usize) = (260, 300);

pub struct WingItem { pub entry: WingEntry, pub thumb: Option<TextureHandle>, pub tried: bool, pub info: String }

/// Live-Bilder der Wings unter dem Mauszeiger (nur Textur, Flügel in Ruhestellung). Bilder entstehen erst, wenn sie gebraucht werden.
pub struct WingHover { id: String, sk: SkinTex, imgs: HashMap<usize, TextureHandle>, since: Option<f64> }

/// Eine gewählte Datei: `changed` = neu gewählt (sonst die vorhandene aus der Bibliothek)
pub struct Part<T> { name: String, bytes: Vec<u8>, changed: bool, data: T }
pub struct TexPart { name: String, ext: String, bytes: Vec<u8>, changed: bool, raw: (u32, u32), info: TexInfo }

pub struct WingDlg {
    id: Option<String>,
    name: String,
    model: Option<Part<WingModel>>,
    tex: Option<TexPart>,
    mcmeta: Option<(String, bool)>, // (Name, neu gewählt)
    mc_text: Option<String>,
    anim: Option<Part<Value>>,
    desc: Option<Part<()>>,
    frame_ms: u32,
    error: Option<String>,
    confirm_delete: bool,
    preview: Option<SkinTex>,
    dirty: bool,
    viewer: Viewer,
}

#[derive(Default)]
pub struct WingsState {
    pub items: Vec<WingItem>,
    pub selected: Option<String>,
    pub hover: Option<WingHover>,
    pub dlg: Option<Box<WingDlg>>,
    pub open_own: bool,
}

pub enum WAct { Select(Option<String>), Add, Folder, Edit }

/// Das „lebhafteste“ Bild einer animierten Textur (größte Helligkeit mal Deckkraft), z. B. den Blitz – für das Standbild der Karte
fn best_frame(tex: &[u8], frames: u32) -> usize {
    let Ok(img) = image::load_from_memory(tex) else { return 0 };
    let img = img.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let n = (frames.max(1) as usize).min(h.max(1));
    let fh = h / n;
    let step = (w / 32).max(1);
    let (mut best, mut top) = (0, -1.0f64);
    for i in 0..n {
        let mut sum = 0.0f64;
        for y in (i * fh..(i + 1) * fh).step_by(step) {
            for x in (0..w).step_by(step) {
                let p = img.get_pixel(x as u32, y as u32).0;
                sum += (p[0] as f64 + p[1] as f64 + p[2] as f64) * p[3] as f64;
            }
        }
        if sum > top { top = sum; best = i; }
    }
    best
}

fn strip_ext(n: &str) -> String {
    let l = n.to_lowercase();
    for e in [".geo.json", ".anim.json", ".gek.json", ".json", ".png", ".webp", ".mcmeta", ".molang"] { if l.ends_with(e) { return n[..n.len() - e.len()].to_string(); } }
    n.to_string()
}

/// Was ist diese .json? Modell (Java „elements“ / Bedrock „bones“), Animation („animations“) oder Beschreibung (Lunar „gek“)
fn classify(j: &Value) -> Option<&'static str> {
    if !j.is_object() { return None; }
    if j.get("elements").map(|e| e.is_array()).unwrap_or(false) || W::is_bedrock_json(j) { return Some("model"); }
    if j.get("animations").map(|a| a.is_object()).unwrap_or(false) { return Some("anim"); }
    if ["attached_bone", "state_machine", "type"].iter().any(|k| j.get(*k).is_some()) || (j.get("model").is_some() && j.get("texture").is_some()) { return Some("desc"); }
    None
}

impl WingDlg {
    fn new(id: Option<String>) -> Self {
        Self { id, name: "Wings".into(), model: None, tex: None, mcmeta: None, mc_text: None, anim: None, desc: None, frame_ms: C::DEFAULT_FRAME_MS, error: None, confirm_delete: false, preview: None, dirty: true, viewer: Viewer::new(150.0, 8.0) }
    }

    fn mcmeta(&self) -> Result<Option<W::Mcmeta>, anyhow::Error> { match &self.mc_text { Some(t) => W::parse_mcmeta(t), None => Ok(None) } }

    /// Bildgröße/Bilderzahl aus Textur + .mcmeta (die .mcmeta darf auch später dazukommen)
    fn refresh_texture(&mut self) -> anyhow::Result<()> {
        let mc = self.mcmeta()?;
        if let Some(t) = &mut self.tex { t.info = W::texture_info(t.raw.0, t.raw.1, mc.as_ref())?; }
        Ok(())
    }

    /// Dateien (Auswahldialog oder Ziehen) sortieren und prüfen: Modell, Textur, .mcmeta, Animation, Beschreibung
    fn apply(&mut self, paths: &[PathBuf]) {
        self.error = None;
        if let Err(e) = self.apply_inner(paths) { self.error = Some(e.to_string()); }
        self.dirty = true;
    }

    fn apply_inner(&mut self, paths: &[PathBuf]) -> anyhow::Result<()> {
        let (mut new_tex, mut new_mc, mut new_model, mut any) = (false, false, false, false);
        let read = |p: &PathBuf, max: usize, what: &str| -> anyhow::Result<Vec<u8>> {
            if std::fs::metadata(p).map(|m| m.len() as usize > max).unwrap_or(false) { anyhow::bail!("{what}"); }
            Ok(std::fs::read(p)?)
        };
        for p in paths {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let l = name.to_lowercase();
            if l.ends_with(".molang") { any = true; continue; } // gemeinsame Funktionen des Clients: für die Vorschau nicht nötig
            if l.ends_with(".mcmeta") {
                let b = read(p, 64 * 1024, "Die .mcmeta ist zu groß.")?;
                self.mc_text = Some(String::from_utf8_lossy(&b).to_string());
                self.mcmeta = Some((name, true));
                new_mc = true; any = true;
            } else if l.ends_with(".png") || l.ends_with(".webp") {
                let b = read(p, W::MAX_TEXTURE_BYTES, "Die Textur ist zu groß (max. 16 MB).")?;
                let ext = if l.ends_with(".webp") { "webp" } else { "png" };
                let raw = W::image_size(&b, ext)?;
                self.tex = Some(TexPart { name: name.clone(), ext: ext.into(), bytes: b, changed: true, raw, info: TexInfo { width: raw.0, height: raw.1, frames: 1 } });
                self.frame_ms = C::DEFAULT_FRAME_MS;
                new_tex = true; any = true;
                // .mcmeta neben der Textur (name.png.mcmeta oder name.mcmeta) wird mitgelesen, wenn keine gewählt wurde
                if !paths.iter().any(|q| q.extension().map(|e| e.eq_ignore_ascii_case("mcmeta")).unwrap_or(false)) {
                    let mut a = p.clone().into_os_string(); a.push(".mcmeta");
                    for c in [PathBuf::from(a), p.with_extension("mcmeta")] {
                        if std::fs::metadata(&c).map(|m| m.len() <= 64 * 1024).unwrap_or(false) {
                            if let Ok(t) = std::fs::read_to_string(&c) { self.mc_text = Some(t); self.mcmeta = Some((c.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), true)); new_mc = true; break; }
                        }
                    }
                }
            } else if l.ends_with(".json") {
                let b = read(p, W::MAX_MODEL_BYTES, &format!("„{name}“ ist zu groß (max. 2 MB)."))?;
                let j: Value = serde_json::from_str(String::from_utf8_lossy(&b).trim_start_matches('\u{feff}')).map_err(|_| anyhow::anyhow!("„{name}“ ist kein gültiges JSON."))?;
                match classify(&j) {
                    Some("model") => {
                        let data = W::parse_model_value(&j)?;
                        if self.id.is_none() && self.name == "Wings" { self.name = strip_ext(&name).replace(['_', '.'], " ").trim().chars().take(W::MAX_NAME_LEN).collect(); if self.name.is_empty() { self.name = "Wings".into(); } }
                        self.model = Some(Part { name, bytes: b, changed: true, data });
                        new_model = true;
                    }
                    Some("anim") => {
                        if b.len() > W::MAX_SIDE_BYTES { anyhow::bail!("Die Animationsdatei ist zu groß (max. 1 MB)."); }
                        self.anim = Some(Part { name, bytes: b, changed: true, data: j });
                    }
                    Some(_) => self.desc = Some(Part { name, bytes: b, changed: true, data: () }),
                    None => anyhow::bail!("„{name}“ konnte ich nicht zuordnen (weder Modell, noch Animation, noch Beschreibung)."),
                }
                any = true;
            }
        }
        if !any { anyhow::bail!("Bitte Modell (.json), Textur (.png oder .webp) und optional .mcmeta, Animation und Beschreibung wählen."); }
        self.refresh_texture()?;
        // Tempo: .mcmeta (frametime × 50 ms) > Vorschlag des Modells („frame_ms“) > etwa 1 s pro Durchlauf
        if let Some(t) = &self.tex {
            if t.info.frames > 1 && (new_tex || new_mc || new_model) {
                let mc = self.mcmeta().ok().flatten();
                self.frame_ms = C::clamp_frame_ms(mc.map(|m| m.frame_ms).or(self.model.as_ref().and_then(|m| m.data.frame_ms())).unwrap_or_else(|| C::auto_frame_ms(t.info.frames)) as f64);
            }
        }
        Ok(())
    }
}

fn pick_files() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new().set_title("Wings-Dateien auswählen (Modell, Textur, optional .mcmeta, Animation, Beschreibung)")
        .add_filter("Wings (.json, .png, .webp, .mcmeta)", &["json", "png", "webp", "mcmeta", "molang"]).pick_files()
}

impl App {
    /// Quelle der Figur (gewählter Skin oder Steve) für Vorschauen
    fn wing_figure_src(&self) -> Option<(Vec<u8>, String)> {
        self.skins.selected.as_ref().and_then(|s| self.skin_store.read_png(s).map(|p| (p, self.skins.items.iter().find(|i| &i.entry.id == s).map(|i| i.entry.model.clone()).unwrap_or_else(|| "classic".into()))))
            .or_else(|| { let d = self.skins.defaults.iter().find(|d| d.skin.key == "steve").or(self.skins.defaults.first())?; Some((d.skin.png.clone(), d.skin.model.clone())) })
    }

    pub(super) fn refresh_wings(&mut self) {
        let (sel, list) = self.wing_store.list();
        self.cos.wings.selected = sel;
        let old: HashMap<String, WingItem> = std::mem::take(&mut self.cos.wings.items).into_iter().map(|i| (i.entry.id.clone(), i)).collect();
        self.cos.wings.items = list.into_iter().map(|e| match old.get(&e.id) {
            // Bild nur neu bauen, wenn sich die Wings geändert haben
            Some(o) if o.thumb.is_some() && o.entry.model == e.model && o.entry.texture == e.texture && o.entry.frames == e.frames && o.entry.width == e.width && o.entry.height == e.height && o.entry.animation == e.animation && o.entry.name == e.name => WingItem { entry: e, thumb: o.thumb.clone(), tried: true, info: o.info.clone() },
            _ => WingItem { entry: e, thumb: None, tried: false, info: String::new() },
        }).collect();
        self.cos.wings.hover = None;
    }

    /// Standbild der Karte: Flügel von hinten ohne Spieler (bei animierten Wings das lebhafteste Bild)
    fn build_wing_thumb(&self, ctx: &egui::Context, e: &WingEntry) -> (Option<TextureHandle>, String) {
        let Some(asset) = self.wing_store.asset(e) else { return (None, "Datei nicht lesbar".into()) };
        let info = asset.model.count_text();
        let Some((png, m)) = self.wing_figure_src() else { return (None, info) };
        let Some(sk) = SkinTex::new(ctx, "wing-thumb", &png, &m) else { return (None, info) };
        let sk = sk.with_wings(Some(&asset)).wings_only();
        if e.animated() { sk.set_wing_frame(best_frame(&asset.tex, e.frames)); }
        let img = skin3d::snapshot(&sk, THUMB, 180.0, 8.0, 100.0, 0.0, 3);
        (Some(ctx.load_texture("wing-thumb", img, TextureOptions::LINEAR)), info)
    }

    pub(super) fn wing_act(&mut self, ctx: &egui::Context, a: WAct) {
        match a {
            WAct::Select(id) => match self.wing_store.select(id.as_deref()) { Ok(()) => self.refresh_cosmetics(ctx), Err(e) => self.say(e.to_string(), true) },
            WAct::Add => { if let Some(f) = pick_files() { self.open_wing_dialog(ctx, None, Some(f)); } }
            WAct::Folder => { let d = self.wing_store.dir(); let _ = std::fs::create_dir_all(&d); open_path(&d); }
            WAct::Edit => { if let Some(id) = self.cos.wings.selected.clone() { self.open_wing_dialog(ctx, Some(id), None); } }
        }
    }

    /// Dateien auf das Fenster gezogen (Wings-Tab)
    pub(super) fn wings_drop(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if let Some(d) = self.cos.wings.dlg.as_mut() { d.apply(&paths); } else { self.open_wing_dialog(ctx, None, Some(paths)); }
    }

    /// Neu (id = None, mit gewählten Dateien) oder bearbeiten (id = vorhandene Wings)
    fn open_wing_dialog(&mut self, _ctx: &egui::Context, id: Option<String>, first: Option<Vec<PathBuf>>) {
        let mut d = Box::new(WingDlg::new(id.clone()));
        if let Some(id) = id {
            let Some(e) = self.cos.wings.items.iter().find(|i| i.entry.id == id).map(|i| i.entry.clone()) else { return };
            let Some(a) = self.wing_store.asset(&e) else { self.say("Diese Wings lassen sich nicht lesen.", true); return };
            let rd = |f: &str| std::fs::read(self.wing_store.dir().join(f.replace('/', std::path::MAIN_SEPARATOR_STR))).unwrap_or_default();
            d.name = e.name.clone();
            d.frame_ms = e.frame_ms;
            d.model = Some(Part { name: e.model.clone(), bytes: Vec::new(), changed: false, data: a.model.clone() });
            d.tex = Some(TexPart { name: e.texture.clone(), ext: if e.texture.to_lowercase().ends_with(".webp") { "webp".into() } else { "png".into() }, bytes: a.tex.clone(), changed: false,
                raw: (e.width, e.height * e.frames.max(1)), info: TexInfo { width: e.width, height: e.height, frames: e.frames } });
            if let Some(m) = &e.mcmeta { d.mc_text = std::fs::read_to_string(self.wing_store.dir().join(m.replace('/', std::path::MAIN_SEPARATOR_STR))).ok(); d.mcmeta = Some((m.clone(), false)); }
            if let (Some(n), Some(v)) = (&e.animation, a.anim.clone()) { d.anim = Some(Part { name: n.clone(), bytes: rd(n), changed: false, data: v }); }
            if let Some(n) = &e.descriptor { d.desc = Some(Part { name: n.clone(), bytes: rd(n), changed: false, data: () }); }
        }
        if let Some(f) = first { d.apply(&f); }
        self.cos.wings.dlg = Some(d);
    }

    // ---------- Seitenleiste links (unter der Figur) ----------
    pub(super) fn wings_side(&mut self, ui: &mut egui::Ui, left_w: f32, out: &mut dyn FnMut(WAct)) {
        let pal = self.pal.clone();
        let sel = self.cos.wings.selected.as_ref().and_then(|id| self.cos.wings.items.iter().find(|i| &i.entry.id == id));
        match sel {
            Some(_) => {
                ui.add_space(8.0);
                let official = self.cos.wings.items.iter().any(|i| i.entry.official() && Some(&i.entry.id) == self.cos.wings.selected.as_ref());
                if !official && ui::pill_button_icon(ui, &pal, Icon::Brush, "WINGS BEARBEITEN", vec2(214.0_f32.min(left_w), 38.0), 11.0).clicked() { out(WAct::Edit); }
            }
            None => { ui.label(RichText::new("Keine Wings ausgewählt.").font(body(19.0)).color(pal.muted)); }
        }
    }

    // ---------- Bibliothek rechts ----------
    pub(super) fn wing_sections(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, now: f64, out: &mut dyn FnMut(WAct)) {
        let pal = self.pal.clone();
        // Karten bauen sich ihr Bild bei Bedarf selbst (eine pro Bild, damit die Seite nicht hängt)
        if let Some(i) = self.cos.wings.items.iter().position(|i| !i.tried) {
            let e = self.cos.wings.items[i].entry.clone();
            let (thumb, info) = self.build_wing_thumb(ctx, &e);
            let it = &mut self.cos.wings.items[i];
            it.tried = true; it.thumb = thumb; it.info = info;
            ctx.request_repaint();
        }
        use super::cosmetics_ui::CapeCat;
        let cat = self.cos.cat;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (c, label) in [(CapeCat::All, "ALLE"), (CapeCat::Own, "EIGENE"), (CapeCat::Fav, "FAVORITEN"), (CapeCat::Client, "CRAFTERCLIENT"), (CapeCat::Creator, "CREATOR"), (CapeCat::Vanilla, "VANILLA"), (CapeCat::Community, "COMMUNITY")] {
                let (r, resp) = ui.allocate_exact_size(vec2(label.len() as f32 * 9.0 + 26.0, 36.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let on = cat == c;
                ui.painter().rect(r, Rounding::same(4.0), if on { pal.sel } else if resp.hovered() { pal.pill_hover } else { pal.card() }, Stroke::new(if on { 1.6_f32 } else { 1.0_f32 }, if on { pal.accent_text } else { pal.line() }));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, label, display_bold(10.0), if on { pal.text } else { pal.text2 });
                if resp.clicked() { self.cos.cat = c; }
            }
        });
        ui.add_space(8.0);
        let full = ui.available_width() - 14.0;
        let own = cat == CapeCat::Own;
        ui.horizontal_wrapped(|ui| {
            super::detail_ui::search_box(ui, &pal, &mut self.cos.query, "Wings suchen …", if own && full >= 520.0 { full - 236.0 } else { full });
            if own {
                if ui::pill_button(ui, &pal, "HOCHLADEN", vec2(128.0, 36.0), 11.0).clicked() { out(WAct::Add); }
                if ui::pill_button(ui, &pal, "ORDNER", vec2(92.0, 36.0), 11.0).clicked() { out(WAct::Folder); }
            }
        });
        ui.add_space(10.0);

        self.cos.grid_off = ui.cursor().min.y - ui.min_rect().top();
        let gap = 12.0;
        let cols = ((full + gap) / (148.0 + gap)).floor().max(2.0) as usize;
        let cw = (full - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = cw * 1.6;
        if (self.cos.card_h - ch).abs() > 0.5 { self.cos.card_h = ch; ctx.request_repaint(); }
        let preview = true;
        let selected = self.cos.wings.selected.clone();
        let mut toggle_fav: Option<String> = None;

        let mut hover = self.cos.wings.hover.take();
        let mut hovered_any = false;
        enum Tile { Upload, NoWings, Wing(usize) }
        let q = self.cos.query.to_lowercase();
        let mut tiles: Vec<Tile> = vec![];
        if q.is_empty() {
            if own { tiles.push(Tile::Upload); }
            if matches!(cat, CapeCat::All | CapeCat::Own) { tiles.push(Tile::NoWings); }
        }
        for (i, it) in self.cos.wings.items.iter().enumerate() {
            let show = match cat {
                CapeCat::All => true,
                CapeCat::Own => !it.entry.official(),
                CapeCat::Client => it.entry.official() && it.entry.category() != "creators",
                CapeCat::Creator => it.entry.official() && it.entry.category() == "creators",
                CapeCat::Fav => self.cos.favs.contains(&format!("wing-{}", it.entry.id)),
                _ => false,
            };
            if show && it.entry.name.to_lowercase().contains(&q) { tiles.push(Tile::Wing(i)); }
        }
        if tiles.is_empty() {
            let t = if !q.is_empty() { "Keine Treffer." } else if cat == CapeCat::Fav { "Noch keine Favoriten. Klick auf das Herz bei Wings." } else { "Hier ist noch nichts drin." };
            ui.add(egui::Label::new(RichText::new(t).font(body(19.0)).color(pal.muted)).wrap(true));
        }
        for row in tiles.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for t in row {
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    match t {
                        Tile::Upload => {
                            ui.painter().rect(rect, Rounding::same(4.0), if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(1.0_f32, pal.line()));
                            ui::icon(ui.painter(), Icon::Plus, Rect::from_center_size(rect.center() - vec2(0.0, 30.0), vec2(32.0, 32.0)), pal.text);
                            ui.painter().text(pos2(rect.center().x, rect.bottom() - 38.0), Align2::CENTER_CENTER, "Hochladen", body(20.0), pal.text);
                            ui.painter().text(pos2(rect.center().x, rect.bottom() - 18.0), Align2::CENTER_CENTER, "Modell + Textur", body(15.0), pal.muted);
                            if resp.on_hover_text("Modell (.json / .geo.json) und Textur (.png / .webp), optional .mcmeta, .anim.json und .gek.json.\nAlle Dateien zusammen auswählen oder hierher ziehen.").clicked() { out(WAct::Add); }
                        }
                        Tile::NoWings => {
                            let sel = selected.is_none();
                            ui.painter().rect(rect, Rounding::same(4.0), if sel { pal.sel } else if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(if sel { 1.8_f32 } else { 1.0_f32 }, if sel { pal.accent_text } else { pal.line() }));
                            ui::icon(ui.painter(), Icon::Ban, Rect::from_center_size(rect.center() - vec2(0.0, 30.0), vec2(36.0, 36.0)), pal.muted);
                            ui.painter().text(pos2(rect.center().x, rect.bottom() - 38.0), Align2::CENTER_CENTER, "Keine Wings", body(20.0), pal.text);
                            if resp.clicked() { out(WAct::Select(None)); }
                        }
                        Tile::Wing(i) => {
                            let it = &self.cos.wings.items[*i];
                            let e = &it.entry;
                            let sel = selected.as_deref() == Some(&e.id);
                            ui.painter().rect(rect, Rounding::same(4.0), if sel { pal.sel } else if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(if sel { 1.8_f32 } else { 1.0_f32 }, if sel { pal.accent_text } else { pal.line() }));
                            // Bildfläche: Verhältnis des Kartenbilds, eingepasst
                            let area = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(cw - 16.0, ch - 76.0));
                            let k = (area.width() / THUMB.0 as f32).min(area.height() / THUMB.1 as f32);
                            let img = Rect::from_center_size(area.center(), vec2(THUMB.0 as f32 * k, THUMB.1 as f32 * k));
                            let mut shown = it.thumb.as_ref();
                            if preview && e.animated() && resp.hovered() {
                                if hover.as_ref().map(|h| h.id != e.id).unwrap_or(true) {
                                    hover = self.wing_store.asset(e).and_then(|a| {
                                        let (png, m) = self.wing_figure_src()?;
                                        let sk = SkinTex::new(ctx, "wing-hover", &png, &m)?.with_wings(Some(&a)).wings_only();
                                        Some(WingHover { id: e.id.clone(), sk, imgs: HashMap::new(), since: None })
                                    });
                                }
                                if let Some(h) = hover.as_mut() {
                                    hovered_any = true;
                                    let since = *h.since.get_or_insert(now); // beim Überfahren mit dem ersten Bild anfangen
                                    let f = frame_at(now - since, e.frames, e.frame_ms) % e.frames.max(1) as usize;
                                    if !h.imgs.contains_key(&f) {
                                        h.sk.set_wing_frame(f);
                                        let im = skin3d::snapshot(&h.sk, THUMB, 180.0, 8.0, 100.0, crate::skinmesh::WING_REST, 2);
                                        h.imgs.insert(f, ctx.load_texture("wing-hover", im, TextureOptions::LINEAR));
                                    }
                                    shown = h.imgs.get(&f);
                                    crate::ui::anim_repaint(ctx, until_next_frame(now - since, e.frame_ms));
                                }
                            }
                            if let Some(t) = shown { ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                            let tp = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                            super::cosmetics_ui::card_name(&tp, rect, &e.name, body(19.0), pal.text);
                            if e.animated() { super::cosmetics_ui::anim_badge(ui.painter(), rect, pal.green); }
                            let key = format!("wing-{}", e.id);
                            let h = Rect::from_min_size(pos2(rect.right() - 32.0, rect.top() + 4.0), vec2(28.0, 28.0));
                            let hr = ui.interact(h, ui.id().with(("fav", &key)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Favorit");
                            ui.painter().rect_filled(h, Rounding::same(4.0), Color32::from_black_alpha(if hr.hovered() { 170 } else { 110 }));
                            if self.cos.favs.contains(&key) { super::hub_ui::fill_heart(ui.painter(), h.shrink(6.0), Color32::from_rgb(235, 80, 100)); }
                            else { super::hub_ui::draw_heart(ui.painter(), h.shrink(6.0), Color32::WHITE); }
                            if hr.clicked() { toggle_fav = Some(key); }
                            else if resp.clicked() && !sel { out(WAct::Select(Some(e.id.clone()))); }
                        }
                    }
                }
            });
            ui.add_space(gap - 8.0);
        }
        if let Some(id) = toggle_fav {
            if !self.cos.favs.remove(&id) { self.cos.favs.insert(id); }
            if let Err(e) = crate::util::write_json(&super::cosmetics_ui::favorites_file(), &serde_json::json!(self.cos.favs)) { self.say(e.to_string(), true); }
        }
        if !hovered_any { if let Some(h) = hover.as_mut() { h.since = None; } }
        self.cos.wings.hover = hover;
    }

    // ---------- Dialog: hochladen / bearbeiten ----------
    pub(super) fn wing_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.cos.wings.dlg.take() else { return };
        let pal = self.pal.clone();
        // Vorschau neu bauen, wenn sich Dateien geändert haben
        if d.dirty {
            d.dirty = false;
            d.preview = None;
            if let (Some(m), Some(t)) = (&d.model, &d.tex) {
                let entry: Result<WingEntry, _> = serde_json::from_value(serde_json::json!({ "id": "preview", "name": d.name, "format": m.data.format(), "model": "p/model.json", "texture": "p/texture.png",
                    "width": t.info.width, "height": t.info.height, "frames": t.info.frames, "frameMs": d.frame_ms }));
                if let (Ok(entry), Some((png, sm))) = (entry, self.wing_figure_src()) {
                    let asset = WingAsset { entry, model: m.data.clone(), tex: t.bytes.clone(), anim: d.anim.as_ref().map(|a| a.data.clone()) };
                    d.preview = SkinTex::new(ctx, "wing-dlg", &png, &sm).map(|s| s.with_wings(Some(&asset)));
                }
            }
        }
        if let Some(p) = &d.preview { p.set_wing_ms(d.frame_ms); }

        egui::Area::new(egui::Id::new("wing-dim")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.allocate_rect(r, Sense::click());
            ui.painter().rect_filled(r, 0.0, crate::theme::with_alpha(0, 0, 0, 150));
        });
        // Klick daneben darf die Abdunkelung nicht vor den Dialog holen
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::new("wing-dlg")));
        enum A { Pick, Save, Delete }
        let mut act: Option<A> = None;
        let mut keep = true;
        let editing = d.id.is_some();
        let anim_on = self.prefs.skin_anim;
        egui::Window::new("wing-dlg").title_bar(false).resizable(false).collapsible(false).fixed_size([780.0, 540.0]).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::none().fill(pal.surface).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(26.0)))
            .show(ctx, |ui| {
            ui.label(RichText::new(if editing { "WINGS BEARBEITEN" } else { "WINGS HOCHLADEN" }).font(display_bold(13.0)).color(pal.text));
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let (panel, _) = ui.allocate_exact_size(vec2(270.0, 380.0), Sense::hover());
                ui.painter().rect_filled(panel, Rounding::same(14.0), Color32::from_black_alpha(55));
                if let Some(p) = &d.preview {
                    d.viewer.show(ui, egui::Id::new("wing-dlg-viewer"), panel.shrink2(vec2(20.0, 10.0)), p, anim_on, 104.0);
                } else {
                    ui.painter().text(panel.center(), Align2::CENTER_CENTER, "Vorschau erscheint,\nsobald Modell und\nTextur gewählt sind", body(19.0), pal.muted);
                }
                ui.vertical(|ui| {
                    ui.set_width(430.0);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(RichText::new("DATEIEN").font(display(10.0)).color(pal.muted));
                    let mut line = |ui: &mut egui::Ui, label: &str, text: Option<String>, missing: &str, optional: bool| {
                        let ok = text.is_some();
                        let col = if ok { pal.green } else if optional { pal.muted } else { pal.red };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(label).font(display_bold(9.0)).color(col));
                            let t = match (&text, optional) { (Some(t), _) => t.clone(), (None, true) => format!("{missing} (optional)"), (None, false) => missing.to_string() };
                            ui.add(egui::Label::new(RichText::new(t).font(body(17.0)).color(if ok { pal.text } else { pal.muted })).truncate(true));
                        });
                    };
                    let tex_txt = d.tex.as_ref().map(|t| format!("{} · {}×{}{}", t.name, t.info.width, t.info.height, if t.info.frames > 1 { format!(" · {} Bilder", t.info.frames) } else { String::new() }));
                    let mod_txt = d.model.as_ref().map(|m| format!("{} · {} · {}", m.name, if m.data.is_bedrock() { "Bedrock" } else { "Java" }, m.data.count_text()));
                    line(ui, "MODELL", mod_txt, "fehlt (.json)", false);
                    line(ui, "TEXTUR", tex_txt, "fehlt (.png oder .webp)", false);
                    line(ui, ".MCMETA", d.mcmeta.as_ref().map(|m| m.0.clone()), "keine", true);
                    line(ui, "ANIMATION", d.anim.as_ref().map(|a| a.name.clone()), "keine", true);
                    line(ui, "BESCHREIBUNG", d.desc.as_ref().map(|a| format!("{} (wird aufbewahrt)", a.name)), "keine", true);
                    if ui::pill_button_icon(ui, &pal, Icon::Upload, if editing { "DATEIEN ERSETZEN / ERGÄNZEN" } else { "DATEIEN WÄHLEN" }, vec2(300.0, 38.0), 11.0).clicked() { act = Some(A::Pick); }
                    if d.tex.as_ref().map(|t| t.info.frames > 1).unwrap_or(false) {
                        ui.label(RichText::new("ABSPIELTEMPO").font(display(10.0)).color(pal.muted));
                        ui.horizontal(|ui| {
                            if ui::pill_button(ui, &pal, "−", vec2(40.0, 34.0), 16.0).clicked() { d.frame_ms = C::step_frame_ms(d.frame_ms, -1); }
                            ui.add_sized([150.0, 34.0], egui::Label::new(RichText::new(format!("{} FPS · {} ms", C::fps(d.frame_ms), d.frame_ms)).font(body(22.0)).color(pal.text)));
                            if ui::pill_button(ui, &pal, "+", vec2(40.0, 34.0), 16.0).clicked() { d.frame_ms = C::step_frame_ms(d.frame_ms, 1); }
                        });
                    }
                    ui.add(egui::Label::new(RichText::new("Modell: Java (.json aus Blockbench „Java Block/Item“) oder Bedrock (.geo.json). Textur: .png oder .webp; eine Animation besteht aus Bildern untereinander, die Größe steht in der .mcmeta (sonst quadratisch). Alle Dateien zusammen auswählen oder ins Fenster ziehen.").font(body(16.0)).color(pal.muted)).wrap(true));
                    if let Some(e) = &d.error { ui.add(egui::Label::new(RichText::new(e).font(body(18.0)).color(pal.red)).wrap(true)); }
                    ui.label(RichText::new("NAME").font(display(10.0)).color(pal.muted));
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(430.0).char_limit(W::MAX_NAME_LEN).margin(vec2(10.0, 6.0)));
                    if editing {
                        let label = if d.confirm_delete { "WIRKLICH LÖSCHEN?" } else { "WINGS LÖSCHEN" };
                        if ui::button_icon(ui, pal.red, pal.red.gamma_multiply(1.25), Icon::Trash, label, vec2(220.0, 38.0), 11.0).clicked() {
                            if d.confirm_delete { act = Some(A::Delete); } else { d.confirm_delete = true; }
                        }
                        if d.confirm_delete { ui.label(RichText::new("Das gilt auch für den Client.").font(body(16.0)).color(pal.muted)); }
                    }
                });
            });
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::green_button(ui, &pal, if editing { "WINGS SPEICHERN" } else { "HOCHLADEN" }, vec2(210.0, 40.0), 12.0, true).clicked() { act = Some(A::Save); }
                if ui::pill_button(ui, &pal, "ABBRECHEN", vec2(150.0, 40.0), 12.0).clicked() { keep = false; }
            });
        });
        match act {
            Some(A::Pick) => { if let Some(f) = pick_files() { d.apply(&f); } }
            Some(A::Delete) => if let Some(id) = d.id.clone() {
                match self.wing_store.remove(&id) { Ok(()) => { self.refresh_cosmetics(ctx); keep = false; } Err(e) => d.error = Some(e.to_string()) }
            },
            Some(A::Save) => {
                let res: anyhow::Result<()> = (|| {
                    let (Some(m), Some(t)) = (&d.model, &d.tex) else {
                        anyhow::bail!(if d.model.is_none() { "Es fehlt die Modell-Datei (.json)." } else { "Es fehlt die Textur (.png oder .webp)." });
                    };
                    match &d.id {
                        None => {
                            self.wing_store.add(NewWings { name: d.name.clone(), model: m.bytes.clone(), texture: t.bytes.clone(), texture_ext: t.ext.clone(),
                                mcmeta: d.mc_text.clone(), animation: d.anim.as_ref().map(|a| a.bytes.clone()), descriptor: d.desc.as_ref().map(|a| a.bytes.clone()),
                                frame_ms: Some(d.frame_ms), select: true })?;
                        }
                        Some(id) => {
                            let mut u = WingUpdate { name: Some(d.name.clone()), frame_ms: Some(d.frame_ms), ..Default::default() };
                            if m.changed { u.model = Some(m.bytes.clone()); }
                            if t.changed { u.texture = Some(t.bytes.clone()); u.texture_ext = Some(t.ext.clone()); }
                            if d.mcmeta.as_ref().map(|x| x.1).unwrap_or(false) { u.mcmeta = Some(d.mc_text.clone()); }
                            if let Some(a) = d.anim.as_ref().filter(|a| a.changed) { u.animation = Some(Some(a.bytes.clone())); }
                            if let Some(a) = d.desc.as_ref().filter(|a| a.changed) { u.descriptor = Some(Some(a.bytes.clone())); }
                            self.wing_store.update(id, u)?;
                        }
                    }
                    Ok(())
                })();
                match res {
                    Ok(()) => { self.refresh_cosmetics(ctx); self.say(if editing { "Wings gespeichert." } else { "Wings hinzugefügt und ausgewählt." }, false); keep = false; }
                    Err(e) => d.error = Some(e.to_string()),
                }
            }
            None => {}
        }
        if keep { self.cos.wings.dlg = Some(d); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test-data").join(n) }

    #[test]
    fn dialog_sorts_files_and_names_the_wings() {
        let mut d = WingDlg::new(None);
        d.apply(&[data("engel.json"), data("engel.png")]);
        assert!(d.error.is_none(), "{:?}", d.error);
        assert_eq!(d.name, "engel");
        assert_eq!(d.model.as_ref().unwrap().data.format(), "java");
        assert_eq!(d.tex.as_ref().unwrap().info, TexInfo { width: 64, height: 32, frames: 1 });
        // Unsinn wird mit Grund abgelehnt
        let mut bad = WingDlg::new(None);
        bad.apply(&[data("engel.png"), PathBuf::from("/nicht/da.json")]);
        assert!(bad.error.is_some());
    }

    #[test]
    fn classify_json_kinds() {
        assert_eq!(classify(&serde_json::json!({"elements": []})), Some("model"));
        assert_eq!(classify(&serde_json::json!({"minecraft:geometry": []})), Some("model"));
        assert_eq!(classify(&serde_json::json!({"animations": {}})), Some("anim"));
        assert_eq!(classify(&serde_json::json!({"attached_bone": "x"})), Some("desc"));
        assert_eq!(classify(&serde_json::json!({"foo": 1})), None);
        assert_eq!(strip_ext("Blue_Wings.geo.json"), "Blue_Wings");
    }

    #[test]
    fn best_frame_finds_the_brightest_image() {
        let mut img = image::RgbaImage::from_pixel(8, 8 * 3, image::Rgba([10, 10, 10, 255]));
        for y in 8..16 { for x in 0..8 { img.put_pixel(x, y, image::Rgba([250, 250, 250, 255])); } }
        let mut png = vec![];
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(best_frame(&png, 3), 1);
    }
}
