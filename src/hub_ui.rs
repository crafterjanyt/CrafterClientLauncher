//! Modrinth-Suche (Mods, Resource Packs, Data Packs, Shader) und Bild-Cache für Icons/Avatare.
use super::detail_ui::{search_box, seg_button, trunc};
use super::*;
use crate::content;
use crate::modcache;
use crate::modhub::{self, Hit, PType};
use sha1::{Digest, Sha1};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

// ---------- Bild-Cache ----------

#[derive(Default)]
pub struct ImgCache { map: HashMap<String, Option<TextureHandle>> }

struct Sem { n: Mutex<usize>, cv: Condvar }
static SEM: Sem = Sem { n: Mutex::new(0), cv: Condvar::new() };
const MAX_FETCH: usize = 6;

struct Permit;
impl Permit {
    fn take() -> Permit {
        let mut g = SEM.n.lock().unwrap_or_else(|e| e.into_inner());
        while *g >= MAX_FETCH { g = SEM.cv.wait(g).unwrap_or_else(|e| e.into_inner()); }
        *g += 1;
        Permit
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        *SEM.n.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        SEM.cv.notify_one();
    }
}

/// Bild dekodieren und auf höchstens 128 px verkleinern (RGBA).
pub fn decode_small(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> { decode_max(bytes, 128) }

pub fn decode_max(bytes: &[u8], max: u32) -> Option<(usize, usize, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max || img.height() > max { img.resize(max, max, image::imageops::FilterType::Triangle) } else { img };
    let rgba = img.to_rgba8();
    Some((rgba.width() as usize, rgba.height() as usize, rgba.into_raw()))
}

fn fetch_img(url: &str, max: u32) -> Option<(usize, usize, Vec<u8>)> {
    let _permit = Permit::take();
    let dir = paths::user_data().join("img-cache");
    let file = dir.join(hex::encode(Sha1::digest(url.as_bytes())));
    let bytes = match std::fs::read(&file) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let b = news::fetch_image(url)?;
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(&file, &b);
            b
        }
    };
    decode_max(&bytes, max)
}

pub(super) fn fmt_count(n: u64) -> String {
    if n >= 1_000_000 { return format!("{:.1} Mio.", n as f64 / 1e6).replace('.', ","); }
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push('.'); }
        out.push(c);
    }
    out
}

pub(super) fn rel_long(ts_ms: u64) -> String {
    if ts_ms == 0 { return "–".into(); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let s = now.saturating_sub(ts_ms) / 1000;
    let plural = |n: u64, one: &str, many: &str| if n == 1 { format!("vor 1 {one}") } else { format!("vor {n} {many}") };
    if s < 60 { "gerade eben".into() }
    else if s < 3600 { plural(s / 60, "Minute", "Minuten") }
    else if s < 86_400 { plural(s / 3600, "Stunde", "Stunden") }
    else if s < 86_400 * 7 { plural(s / 86_400, "Tag", "Tagen") }
    else if s < 86_400 * 14 { "letzte Woche".into() }
    else if s < 86_400 * 60 { plural(s / (86_400 * 7), "Woche", "Wochen") }
    else if s < 86_400 * 730 { plural(s / (86_400 * 30), "Monat", "Monaten") }
    else { plural(s / (86_400 * 365), "Jahr", "Jahren") }
}

fn category_de(c: &str) -> String {
    match c {
        "adventure" => "Abenteuer", "cursed" => "Verflucht", "decoration" => "Dekoration", "economy" => "Wirtschaft",
        "equipment" => "Ausrüstung", "food" => "Essen", "game-mechanics" => "Spielmechanik", "library" => "Bibliothek",
        "magic" => "Magie", "management" => "Verwaltung", "minigame" => "Minispiel", "mobs" => "Mobs",
        "optimization" => "Optimierung", "social" => "Sozial", "storage" => "Lagerung", "technology" => "Technik",
        "transportation" => "Transport", "utility" => "Hilfsmittel", "worldgen" => "Weltgenerierung",
        other => return other.split('-').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" "),
    }.to_string()
}

fn loader_info(c: &str) -> Option<(&'static str, Color32)> {
    Some(match c {
        "fabric" => ("Fabric", Color32::from_rgb(0xdb, 0xb0, 0x69)),
        "neoforge" => ("NeoForge", Color32::from_rgb(0xf9, 0x93, 0x4a)),
        "forge" => ("Forge", Color32::from_rgb(0x95, 0x9e, 0xef)),
        "quilt" => ("Quilt", Color32::from_rgb(0xc7, 0x8a, 0xff)),
        "liteloader" => ("LiteLoader", Color32::from_rgb(0x9b, 0xb0, 0xc7)),
        "rift" => ("Rift", Color32::from_rgb(0x9b, 0xb0, 0xc7)),
        _ => return None,
    })
}

fn env_label(h: &Hit) -> &'static str {
    let ok = |v: &str| v == "required" || v == "optional";
    if ok(&h.client_side) && !ok(&h.server_side) { "Client" }
    else if ok(&h.server_side) && !ok(&h.client_side) { "Server" }
    else { "Client oder Server" }
}

fn tag(ui: &mut egui::Ui, pal: &Palette, text: &str, col: Color32) {
    egui::Frame::none().fill(pal.ov(0.08)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(10.0, 3.0)).show(ui, |ui| {
        ui.label(RichText::new(text).font(body(18.0)).color(col));
    });
}

pub(super) fn back_link(ui: &mut egui::Ui, pal: &Palette, text: &str) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), display(12.0), pal.muted);
    let gs = g.size();
    let (rect, resp) = ui.allocate_exact_size(vec2(gs.x + 26.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let col = if resp.hovered() { pal.text } else { pal.muted };
    ui::icon(ui.painter(), Icon::Left, Rect::from_center_size(pos2(rect.left() + 7.0, rect.center().y), vec2(14.0, 14.0)), col);
    ui.painter().text(pos2(rect.left() + 22.0, rect.center().y), egui::Align2::LEFT_CENTER, text, display(12.0), col);
    resp
}

pub struct Browse {
    pub inst: String,
    pub mc: String,
    pub inst_name: String,
    pub ty: PType,
    pub query: String,
    pub sort: usize,
    pub page: u64,
    pub hits: Vec<Hit>,
    pub total: u64,
    pub loading: bool,
    pub error: Option<String>,
    pub req: u64,
    pub edited: Option<std::time::Instant>,
    pub installing: HashSet<String>,
    pub notes: HashMap<String, (String, bool)>,
    pub done: HashSet<String>,
    pub scroll_top: bool,
    /// Besitzer (Organisation oder Autor) je Projekt: (Name, Avatar-URL)
    pub owners: HashMap<String, (String, Option<String>)>,
    /// Geöffnete Projektseite
    pub proj: Option<ProjView>,
}

pub struct ProjView {
    pub hit: Hit,
    /// Direkt aus der Instanz geöffnet: „Zurück“ führt zur Instanz statt zur Suche
    pub direct: bool,
    /// 0 = Beschreibung, 1 = Versionen, 2 = Changelog, 3 = Galerie
    pub tab: u8,
    pub data: Option<Result<modhub::Project, String>>,
    pub blocks: Vec<crate::mdview::Block>,
    pub vers: Option<Result<Vec<modhub::Ver>, String>>,
    /// Changelogs, je Version einmal geparst
    pub logs: Vec<Vec<crate::mdview::Block>>,
    /// SHA-1 der installierten Dateien (wird im Hintergrund ermittelt)
    pub have: std::sync::Arc<Mutex<HashSet<String>>>,
    /// vergrößertes Galeriebild
    pub zoom: Option<usize>,
}

impl App {
    // ----- Bilder -----
    pub(super) fn img(&self, ctx: &egui::Context, key: &str) -> Option<egui::TextureId> {
        let mut c = self.imgs.borrow_mut();
        match c.map.get(key) {
            Some(Some(t)) => return Some(t.id()),
            Some(None) => return None,
            None => {}
        }
        c.map.insert(key.to_string(), None);
        if key.starts_with("http") {
            let (tx, ctx, url) = (self.tx.clone(), ctx.clone(), key.to_string());
            std::thread::spawn(move || {
                let data = fetch_img(&url, 128);
                let _ = tx.send(Msg::Img(url, data));
                ctx.request_repaint();
            });
        } else if let Some(rest) = key.strip_prefix("wicon:") {
            // Weltbild: "wicon:<saves-Ordner>\u{1f}<Weltordner>\u{1f}<Zeitstempel>"
            let mut it = rest.split('\u{1f}');
            let (saves, folder) = (std::path::PathBuf::from(it.next().unwrap_or("")), it.next().unwrap_or("").to_string());
            let (tx, ctx, k) = (self.tx.clone(), ctx.clone(), key.to_string());
            std::thread::spawn(move || {
                let data = crate::content::world_icon(&saves, &folder).and_then(|b| decode_small(&b));
                let _ = tx.send(Msg::Img(k, data));
                ctx.request_repaint();
            });
        } else if key.starts_with("big:https://") || key.starts_with("big:http://") {
            // Große Bilder (Projektbeschreibung): bis 960 px
            let (tx, ctx, k) = (self.tx.clone(), ctx.clone(), key.to_string());
            std::thread::spawn(move || {
                let data = fetch_img(&k[4..], 960);
                let _ = tx.send(Msg::Img(k, data));
                ctx.request_repaint();
            });
        }
        None
    }

    /// Wie `img`, liefert zusätzlich die Bildgröße in Pixeln.
    pub(super) fn img_sized(&self, ctx: &egui::Context, key: &str) -> Option<(egui::TextureId, [usize; 2])> {
        self.img(ctx, key)?;
        match self.imgs.borrow().map.get(key) { Some(Some(t)) => Some((t.id(), t.size())), _ => None }
    }

    pub(super) fn img_ready(&mut self, ctx: &egui::Context, key: String, data: Option<(usize, usize, Vec<u8>)>) {
        if let Some((w, h, rgba)) = data {
            let t = ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), TextureOptions::LINEAR);
            self.imgs.borrow_mut().map.insert(key, Some(t));
        }
    }

    /// Projekt-Icon: hellgrauer Kasten in Bildgröße, darauf das Bild (oder ein Würfel, solange es fehlt).
    pub(super) fn paint_thumb(&self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect, key: Option<&str>, round: f32) {
        let pal = &self.pal;
        ui.painter().rect(rect, Rounding::same(round), pal.ov(0.07), Stroke::new(1.0_f32, pal.line()));
        let tex = key.and_then(|k| self.img(ctx, k));
        match tex {
            // Das Bild füllt den ganzen Kasten; das Grau schimmert nur bei transparenten Stellen durch.
            Some(id) => egui::Image::new(egui::load::SizedTexture::new(id, rect.size())).rounding(Rounding::same(round)).paint_at(ui, rect),
            None => ui::icon(ui.painter(), Icon::Cube, rect.shrink(rect.width() * 0.27), pal.muted),
        }
    }

    /// Runder Avatar (nur wenn das Bild schon da ist).
    pub(super) fn paint_avatar(&self, ui: &mut egui::Ui, ctx: &egui::Context, rect: Rect, key: Option<&str>) {
        if let Some(id) = key.and_then(|k| self.img(ctx, k)) {
            egui::Image::new(egui::load::SizedTexture::new(id, rect.size())).rounding(Rounding::same(rect.width() / 2.0)).paint_at(ui, rect);
        } else {
            ui.painter().circle_filled(rect.center(), rect.width() / 2.0, self.pal.ov(0.12));
        }
    }

    // ----- Details der installierten Inhalte -----
    /// Gespeicherte Details (Festplatten-Cache) sofort auf die Liste anwenden, damit beim Öffnen nichts nachspringt.
    pub(super) fn apply_mod_cache(&self, ctx: &egui::Context, inst: &str, dir: &std::path::Path, items: &mut Vec<content::Item>) {
        for it in items.iter_mut() {
            let Some(e) = modcache::stamp(it, dir).and_then(|s| modcache::get(&s)) else { continue };
            if e.local_done {
                if !e.name.is_empty() { it.name = e.name.clone(); }
                it.version = e.version.clone();
                it.authors = e.authors.clone();
                if e.icon_png.is_some() {
                    let key = format!("emb:{inst}/{}", it.key());
                    let have = matches!(self.imgs.borrow().map.get(&key), Some(Some(_)));
                    if !have {
                        if let Some((w, h, rgba)) = e.icon_bytes().and_then(|b| decode_small(&b)) {
                            let t = ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), TextureOptions::LINEAR);
                            self.imgs.borrow_mut().map.insert(key.clone(), Some(t));
                        }
                    }
                    it.icon = Some(key);
                }
            }
            if let Some(m) = e.meta {
                it.project_id = Some(m.project_id);
                if !m.title.is_empty() { it.name = m.title; }
                if m.icon.is_some() { it.icon = m.icon; }
                it.owner = m.owner;
                it.owner_avatar = m.owner_avatar;
            }
        }
        items.sort_by_key(|i| i.name.to_lowercase());
    }

    /// Fehlende Details im Hintergrund holen (nur was nicht im Cache steht) und im Cache ablegen.
    pub(super) fn spawn_enrich(&self, ctx: &egui::Context, inst: String, dir: std::path::PathBuf) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let items = content::list_content_quick(&dir);
            // 1) lokal: Name, Version, Autoren, eingebettetes Icon
            let todo: Vec<content::Item> = items.iter()
                .filter(|it| it.kind == content::Kind::Mod && !modcache::stamp(it, &dir).and_then(|s| modcache::get(&s)).map_or(false, |e| e.local_done))
                .cloned().collect();
            let mut infos = vec![];
            for li in content::local_info(&dir, &todo) {
                let mut icon_key = None;
                let mut small = None;
                if let Some(bytes) = &li.icon {
                    if let Some(img) = decode_small(bytes) {
                        let k = format!("emb:{inst}/{}", li.key);
                        small = Some(img.clone());
                        let _ = tx.send(Msg::Img(k.clone(), Some(img)));
                        icon_key = Some(k);
                    }
                }
                if let Some(st) = todo.iter().find(|i| i.key() == li.key).and_then(|it| modcache::stamp(it, &dir)) {
                    let (n, v, a) = (li.name.clone(), li.version.clone(), li.authors.clone());
                    modcache::update(&st, |e| {
                        e.name = n; e.version = v; e.authors = a; e.local_done = true;
                        if let Some((w, h, rgba)) = small { e.set_icon_rgba(w, h, rgba); }
                    });
                }
                infos.push((li.key, li.name, li.version, li.authors, icon_key));
            }
            if !infos.is_empty() {
                let _ = tx.send(Msg::DetailLocal { inst: inst.clone(), infos });
                ctx.request_repaint();
                modcache::flush();
            }
            // 2) Modrinth: Projekt, Icon, Besitzer (über SHA-1) – nur für Dateien ohne gespeicherte Daten
            let mut pairs: Vec<(String, String, Option<String>)> = vec![];
            for it in &items {
                let st = modcache::stamp(it, &dir);
                let cached = st.as_ref().and_then(|s| modcache::get(s));
                if cached.as_ref().map_or(false, |e| e.meta.is_some()) { continue; }
                let sha = cached.and_then(|e| e.sha1).or_else(|| modhub::cached_sha1(&dir.join(it.kind.dir()).join(&it.file)));
                if let Some(h) = sha { pairs.push((h, it.key(), st)); }
            }
            if pairs.is_empty() { return; }
            let hashes: Vec<String> = pairs.iter().map(|(h, _, _)| h.clone()).collect();
            if let Ok(map) = modhub::lookup_meta(&hashes) {
                let mut metas = vec![];
                for (h, k, st) in pairs {
                    let m = map.get(&h).cloned();
                    if let Some(st) = st { let (h2, m2) = (h.clone(), m.clone()); modcache::update(&st, |e| { e.sha1 = Some(h2); if m2.is_some() { e.meta = m2; } }); }
                    if let Some(m) = m { metas.push((k, m)); }
                }
                let _ = tx.send(Msg::DetailMeta { inst, metas });
                ctx.request_repaint();
                modcache::flush();
            }
        });
    }


    // ----- Projektseite -----
    /// Projektseite eines installierten Inhalts direkt aus der Instanz öffnen.
    pub(super) fn open_project_direct(&mut self, ctx: &egui::Context, inst: &str, hit: Hit, ty: PType) {
        self.open_browse(ctx, inst);
        let Some(b) = self.browse.as_mut() else { return };
        b.ty = ty;
        let mc = b.mc.clone();
        self.spawn_project(ctx, &hit.id, &mc, ty);
        if let Some(b) = self.browse.as_mut() {
            b.hits.clear();
            b.proj = Some(ProjView { hit, direct: true, tab: 0, data: None, blocks: vec![], vers: None, logs: vec![], zoom: None, have: Default::default() });
        }
        self.browse_search(ctx);
    }

    fn spawn_project(&self, ctx: &egui::Context, pid: &str, mc: &str, ty: PType) {
        let (tx, c, p1) = (self.tx.clone(), ctx.clone(), pid.to_string());
        std::thread::spawn(move || {
            let res = modhub::project(&p1).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MrProject { pid: p1, res });
            c.request_repaint();
        });
        let (tx, c, p2, mc) = (self.tx.clone(), ctx.clone(), pid.to_string(), mc.to_string());
        std::thread::spawn(move || {
            let res = modhub::versions(&p2, &mc, ty).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MrVersions { pid: p2, res });
            c.request_repaint();
        });
    }

    pub(super) fn on_mr_project(&mut self, ctx: &egui::Context, pid: String, res: Result<modhub::Project, String>) {
        let Some(pv) = self.browse.as_mut().and_then(|b| b.proj.as_mut()) else { return };
        if pv.hit.id != pid { return; }
        let mut urls = vec![];
        if let Ok(p) = &res {
            pv.blocks = crate::mdview::parse(&p.body);
            urls = crate::mdview::image_urls(&pv.blocks);
        }
        pv.data = Some(res);
        for u in urls.into_iter().take(40) { let _ = self.img(ctx, &format!("big:{u}")); }
    }

    pub(super) fn on_mr_versions(&mut self, ctx: &egui::Context, pid: String, res: Result<Vec<modhub::Ver>, String>) {
        let Some(pv) = self.browse.as_mut().and_then(|b| b.proj.as_mut()) else { return };
        if pv.hit.id != pid { return; }
        if let Ok(list) = &res { pv.logs = list.iter().map(|v| crate::mdview::parse(&v.changelog)).collect(); }
        pv.vers = Some(res);
        self.scan_installed(ctx);
    }

    /// Welche Dateien sind installiert? Hashen kann dauern, daher im Hintergrund.
    pub(super) fn mark_installed(&mut self, ctx: &egui::Context, pid: &str) {
        if let Some(b) = self.browse.as_mut() { b.done.insert(pid.to_string()); }
        self.scan_installed(ctx);
    }

    fn scan_installed(&self, ctx: &egui::Context) {
        let Some(b) = self.browse.as_ref() else { return };
        let (Some(pv), Ok(dir)) = (b.proj.as_ref(), self.store.dir(&b.inst)) else { return };
        let (have, ty, ctx) = (pv.have.clone(), b.ty, ctx.clone());
        std::thread::spawn(move || {
            let found = modhub::installed_hashes(&dir, ty);
            if let Ok(mut h) = have.lock() { *h = found; }
            ctx.request_repaint();
        });
    }

    /// Wechselt auf (oder installiert) genau diese Version.
    fn browse_switch(&mut self, ctx: &egui::Context, pid: String, version: String) {
        let Some(b) = self.browse.as_mut() else { return };
        let Ok(dir) = self.store.dir(&b.inst) else { return };
        if !b.installing.insert(pid.clone()) { return; }
        b.notes.remove(&pid);
        let (mc, ty) = (b.mc.clone(), b.ty);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = modhub::install_version(&dir, &pid, &version, &mc, ty).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MrInstalled { pid, ty, world_name: None, res });
            ctx.request_repaint();
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn project_ui(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, b: &mut Browse, done: bool, install: &mut Option<Hit>, open: &mut Option<String>, back: &mut bool, switch: &mut Option<String>, dialog: &mut bool) {
        let (ty, mc) = (b.ty, b.mc.clone());
        // nie breiter als der sichtbare Bereich (sonst werden die Knöpfe rechts abgeschnitten)
        let visible = ui.clip_rect().right() - 40.0 - ui.cursor().left();
        if visible > 300.0 { ui.set_max_width(ui.available_width().min(visible)); }
        let Some(pv) = b.proj.as_ref() else { return };
        let busy = b.installing.contains(&pv.hit.id);
        let note = b.notes.get(&pv.hit.id).cloned();
        let owner = b.owners.get(&pv.hit.id).map(|(n, _)| n.clone()).unwrap_or_else(|| pv.hit.author.clone());
        let Some(pv) = b.proj.as_mut() else { return };
        let h = pv.hit.clone();
        let (title, desc, downloads, follows, icon, updated) = match &pv.data {
            Some(Ok(p)) => (p.title.clone(), p.description.clone(), p.downloads, p.followers, p.icon.clone().or(h.icon.clone()), if p.updated > 0 { p.updated } else { h.updated }),
            _ => (h.title.clone(), h.description.clone(), h.downloads, h.follows, h.icon.clone(), h.updated),
        };
        let kind = match ty { PType::Mod => "mod", PType::ResourcePack => "resourcepack", PType::DataPack => "datapack", PType::Shader => "shader" };
        let web = format!("https://modrinth.com/{kind}/{}", h.slug);

        ui.add_space(20.0);
        if back_link(ui, pal, &format!("{} · SUCHERGEBNISSE", ty.tab())).clicked() { *back = true; }
        ui.add_space(10.0);

        let right_w = 230.0;
        let mut buttons = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let size = vec2(right_w, 44.0);
            if busy { ui::green_button(ui, pal, "LÄDT …", size, 13.0, false); }
            else if done {
                if ui::button_icon(ui, pal.green, pal.green_hover, Icon::Swap, "VERSION WECHSELN", size, 12.0).clicked() { *dialog = true; }
            }
            else if ui::button_icon(ui, pal.green, pal.green_hover, Icon::Plus, "INSTALLIEREN", size, 13.0).clicked() { *install = Some(h.clone()); }
            if ui::pill_button(ui, pal, "AUF MODRINTH ÖFFNEN", vec2(right_w, 36.0), 11.0).clicked() { *open = Some(web.clone()); }
            if let Some((n, err)) = &note {
                ui.add_sized(vec2(right_w, 20.0), egui::Label::new(RichText::new(n).font(body(17.0)).color(if *err { pal.err_text } else { pal.green })).wrap(true));
            }
        };

        // Bei wenig Platz stehen die Knöpfe unter dem Kopf statt rechts daneben
        let narrow = ui.available_width() < 900.0;
        ui.horizontal_top(|ui| {
            let (tile, _) = ui.allocate_exact_size(vec2(104.0, 104.0), Sense::hover());
            self.paint_thumb(ui, ctx, tile, icon.as_deref(), 14.0);
            ui.vertical(|ui| {
                let side = if narrow { 0.0 } else { right_w + 10.0 };
                ui.set_width((ui.available_width() - side).max(160.0));
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Label::new(RichText::new(&title).font(body(36.0)).color(pal.text)).wrap(true));
                    ui.label(RichText::new("von").font(body(19.0)).color(pal.muted));
                    ui.label(RichText::new(&owner).font(body(21.0)).color(pal.text2));
                });
                ui.add(egui::Label::new(RichText::new(&desc).font(body(20.0)).color(pal.text2)).wrap(true));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                    draw_download(ui.painter(), r, pal.muted);
                    ui.label(RichText::new(format!("{} Downloads", fmt_count(downloads))).font(body(20.0)).color(pal.text2));
                    ui.add_space(8.0);
                    let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                    draw_heart(ui.painter(), r, pal.muted);
                    ui.label(RichText::new(format!("{} Follower", fmt_count(follows))).font(body(20.0)).color(pal.text2));
                    ui.add_space(8.0);
                    let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
                    draw_clock(ui.painter(), r, pal.muted);
                    ui.label(RichText::new(rel_long(updated)).font(body(20.0)).color(pal.muted));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if ty == PType::Mod { tag(ui, pal, env_label(&h), pal.text2); }
                    for c in h.categories.iter().filter(|c| loader_info(c).is_none() && !["minecraft", "datapack", "iris", "optifine", "vanilla"].contains(&c.as_str())) {
                        tag(ui, pal, &category_de(c), pal.text2);
                    }
                    if ty == PType::Mod { for c in h.categories.iter() { if let Some((n, col)) = loader_info(c) { tag(ui, pal, n, col); } } }
                });
            });
            if !narrow {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    ui.vertical(|ui| buttons(ui));
                });
            }
        });
        if narrow {
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| buttons(ui));
        }
        ui.add_space(14.0);
        let line_y = ui.cursor().top();
        ui.painter().line_segment([pos2(ui.min_rect().left(), line_y), pos2(ui.max_rect().right(), line_y)], Stroke::new(1.0_f32, pal.line()));
        ui.add_space(14.0);

        // Reiter wie bei Modrinth, darunter der Inhalt, Links und Infos am Seitenende
        let has_gallery = matches!(&pv.data, Some(Ok(p)) if !p.gallery.is_empty());
        egui::Frame::none().fill(pal.ov(0.04)).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(4.0)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, label) in [(0u8, "BESCHREIBUNG"), (3, "GALERIE"), (2, "CHANGELOG"), (1, "VERSIONEN")] {
                    if i == 3 && !has_gallery { continue; }
                    if seg_button(ui, pal, label, pv.tab == i).clicked() { pv.tab = i; pv.zoom = None; }
                }
            });
        });
        ui.add_space(14.0);

        self.project_tab(ui, ctx, pal, pv, &h.slug, &mc, ty, done, busy, switch);
        ui.add_space(12.0);
        self.project_footer(ui, pal, pv, &owner, open);
        ui.add_space(30.0);
    }

    fn project_tab(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, pv: &mut ProjView, slug: &str, mc: &str, ty: PType, done: bool, busy: bool, switch: &mut Option<String>) {
        let have = pv.have.lock().map(|h| h.clone()).unwrap_or_default();
        let can_switch = ty != PType::DataPack;
        let muted = |ui: &mut egui::Ui, t: &str| { ui.label(RichText::new(t).font(body(20.0)).color(pal.muted)); };
        if pv.tab == 0 || pv.tab == 3 {
            let p = match &pv.data {
                None => return muted(ui, "Lädt …"),
                Some(Err(e)) => return muted(ui, &format!("Das Projekt konnte nicht geladen werden. {e}")),
                Some(Ok(p)) => p,
            };
            if pv.tab == 0 {
                ui::card(pal).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if pv.blocks.is_empty() { muted(ui, "Keine Beschreibung vorhanden."); }
                    crate::mdview::render(ui, pal, &pv.blocks, &|k: &str| self.img_sized(ctx, k));
                });
                return;
            }
            // Galerie: zwei Spalten, Klick vergrößert, erneuter Klick schließt
            let w = ui.available_width();
            let zoomed = pv.zoom.filter(|i| *i < p.gallery.len());
            let (cols, cw) = if zoomed.is_some() { (1, w) } else { (2, (w - 10.0) / 2.0) };
            let list: Vec<usize> = match zoomed { Some(i) => vec![i], None => (0..p.gallery.len()).collect() };
            for row in list.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    for &i in row {
                        let (url, title, desc) = &p.gallery[i];
                        ui.vertical(|ui| {
                            ui.set_width(cw);
                            let tex = self.img_sized(ctx, &format!("big:{url}"));
                            let h = match tex { Some((_, s)) if zoomed.is_some() => cw * s[1] as f32 / s[0].max(1) as f32, _ => cw * 9.0 / 16.0 };
                            let (r, resp) = ui.allocate_exact_size(vec2(cw, h), Sense::click());
                            match tex {
                                Some((id, _)) => egui::Image::new(egui::load::SizedTexture::new(id, r.size())).rounding(Rounding::same(10.0)).paint_at(ui, r),
                                None => { ui.painter().rect_filled(r, Rounding::same(10.0), pal.ov(0.06)); }
                            }
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { pv.zoom = if zoomed.is_some() { None } else { Some(i) }; }
                            if !title.is_empty() { ui.label(RichText::new(title).font(body(19.0)).color(pal.text)); }
                            if !desc.is_empty() { ui.add(egui::Label::new(RichText::new(desc).font(body(17.0)).color(pal.muted)).wrap(true)); }
                        });
                    }
                });
                ui.add_space(10.0);
            }
            return;
        }
        let list = match &pv.vers {
            None => return muted(ui, "Lädt …"),
            Some(Err(e)) => return muted(ui, &format!("Die Versionen konnten nicht geladen werden. {e}")),
            Some(Ok(l)) if l.is_empty() => return muted(ui, &format!("Keine Version für Minecraft {mc} gefunden.")),
            Some(Ok(l)) => l,
        };
        muted(ui, &format!("Versionen für Minecraft {mc}"));
        if pv.tab == 1 {
            let kind = match ty { PType::Mod => "mod", PType::ResourcePack => "resourcepack", PType::DataPack => "datapack", PType::Shader => "shader" };
            let web = format!("https://modrinth.com/{kind}/{slug}");
            if let Some(id) = super::versions_ui::version_table(ui, pal, list, &have, done, can_switch, busy, &web) { *switch = Some(id); }
            return;
        }
        for (idx, v) in list.iter().enumerate() {
            ui::card(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.horizontal_wrapped(|ui| {
                    let (txt, col) = match v.kind.as_str() { "release" => ("Release", pal.green), "beta" => ("Beta", Color32::from_rgb(230, 170, 70)), _ => ("Alpha", pal.err_text) };
                    tag(ui, pal, txt, col);
                    ui.label(RichText::new(if v.name.is_empty() { &v.number } else { &v.name }).font(body(22.0)).color(pal.text));
                    ui.label(RichText::new(rel_long(v.published)).font(body(18.0)).color(pal.muted));
                });
                match pv.logs.get(idx).filter(|b| !b.is_empty()) {
                    Some(blocks) => { ui.push_id(idx, |ui| crate::mdview::render(ui, pal, blocks, &|k: &str| self.img_sized(ctx, k))); }
                    None => muted(ui, "Kein Changelog angegeben."),
                }
            });
            ui.add_space(6.0);
        }
    }

    /// Links, Ersteller und Details am Ende der Seite
    fn project_footer(&self, ui: &mut egui::Ui, pal: &Palette, pv: &ProjView, owner: &str, open: &mut Option<String>) {
        let Some(Ok(p)) = &pv.data else { return };
        let boxed = |ui: &mut egui::Ui, title: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui::card(pal).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).font(body(22.0)).color(pal.text));
                add(ui);
            });
            ui.add_space(8.0);
        };
        let line = |ui: &mut egui::Ui, t: String| { ui.label(RichText::new(t).font(body(18.0)).color(pal.text2)); };
        if !p.links.is_empty() {
            boxed(ui, "Links", &mut |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, url) in &p.links {
                        if ui::pill_button(ui, pal, &label.to_uppercase(), vec2(label.chars().count() as f32 * 9.5 + 40.0, 32.0), 11.0).clicked() { *open = Some(url.clone()); }
                    }
                });
            });
        }
        boxed(ui, "Ersteller", &mut |ui| line(ui, owner.to_string()));
        boxed(ui, "Details", &mut |ui| {
            if !p.license.is_empty() { line(ui, format!("Lizenz: {}", p.license)); }
            if p.published > 0 { line(ui, format!("Veröffentlicht: {}", rel_long(p.published))); }
            if p.updated > 0 { line(ui, format!("Aktualisiert: {}", rel_long(p.updated))); }
        });
    }

    // ----- Suche -----
    pub(super) fn open_browse(&mut self, ctx: &egui::Context, id: &str) {
        let Some(inst) = self.store.get(id) else { return };
        self.browse = Some(Browse {
            inst: id.to_string(), mc: inst.mc_version.clone(), inst_name: inst.name.clone(), ty: PType::Mod, query: String::new(), sort: 0, page: 0,
            hits: vec![], total: 0, loading: false, error: None, req: 0, edited: None, installing: HashSet::new(),
            notes: HashMap::new(), done: HashSet::new(), scroll_top: false, owners: HashMap::new(), proj: None,
        });
        self.browse_search(ctx);
    }

    pub(super) fn close_browse(&mut self, ctx: &egui::Context) {
        self.browse = None;
        if let Some(id) = self.detail.as_ref().map(|d| d.id.clone()) { self.detail_reload_content(ctx, &id); }
    }

    pub(super) fn browse_search(&mut self, ctx: &egui::Context) {
        self.req_seq += 1;
        let req = self.req_seq;
        let Some(b) = self.browse.as_mut() else { return };
        b.req = req;
        b.loading = true;
        b.error = None;
        b.edited = None;
        let (q, mc, sort, off, ty) = (b.query.clone(), b.mc.clone(), modhub::SORTS[b.sort].0.to_string(), b.page * modhub::PAGE, b.ty);
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = modhub::search(&q, &mc, &sort, off, ty).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MrSearch { req, res });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_mr_search(&mut self, ctx: &egui::Context, req: u64, res: Result<modhub::SearchRes, String>) {
        let Some(b) = self.browse.as_mut() else { return };
        if b.req != req { return; }
        b.loading = false;
        match res {
            Ok(r) => {
                b.hits = r.hits;
                b.total = r.total;
                b.error = None;
                // Besitzer (Organisation oder Autor) nachladen
                let ids: Vec<String> = b.hits.iter().map(|h| h.id.clone()).filter(|id| !b.owners.contains_key(id)).collect();
                if !ids.is_empty() {
                    let (tx, ctx) = (self.tx.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let owners: Vec<(String, (String, Option<String>))> = modhub::owners_for_ids(&ids).into_iter().collect();
                        let _ = tx.send(Msg::MrOwners(owners));
                        ctx.request_repaint();
                    });
                }
            }
            Err(e) => b.error = Some(e),
        }
    }

    pub(super) fn on_mr_owners(&mut self, owners: Vec<(String, (String, Option<String>))>) {
        if let Some(b) = self.browse.as_mut() { b.owners.extend(owners); }
    }

    pub(super) fn browse_install(&mut self, ctx: &egui::Context, hit: &Hit, world: Option<(String, String)>) {
        let Some(b) = self.browse.as_mut() else { return };
        let Ok(dir) = self.store.dir(&b.inst) else { return };
        b.installing.insert(hit.id.clone());
        b.notes.remove(&hit.id);
        let (mc, ty, pid) = (b.mc.clone(), b.ty, hit.id.clone());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let world_dir = world.as_ref().map(|(folder, _)| dir.join("saves").join(folder));
            let res = modhub::install(&dir, &pid, &mc, ty, world_dir.as_deref()).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MrInstalled { pid, ty, world_name: world.map(|w| w.1), res });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_mr_installed(&mut self, ctx: &egui::Context, pid: String, ty: PType, world_name: Option<String>, res: Result<Vec<String>, String>) {
        let Some(b) = self.browse.as_mut() else { return };
        b.installing.remove(&pid);
        let rescan = res.is_ok();
        match res {
            Ok(files) => {
                if let Some(w) = world_name { b.notes.insert(pid, (format!("In Welt „{w}“ installiert."), false)); return; }
                b.done.insert(pid.clone());
                let deps = files.len().saturating_sub(1);
                if deps > 0 { b.notes.insert(pid, (format!("+ {deps} benötigte Mod{} mit installiert", if deps > 1 { "s" } else { "" }), false)); }
                else if let Some(n) = ty.done_note() { b.notes.insert(pid, (n.to_string(), false)); }
            }
            Err(e) => { b.notes.insert(pid, (e, true)); }
        }
        if rescan { self.scan_installed(ctx); }
    }

    /// Data Packs gehören in eine Welt: erst eine auswählen lassen.
    fn browse_ask_world(&mut self, hit: Hit) {
        let Some(b) = self.browse.as_mut() else { return };
        let worlds: Vec<(String, String)> = self.store.dir(&b.inst).ok()
            .map(|d| content::list_worlds(&d.join("saves")).into_iter().map(|w| (w.folder, w.name)).collect()).unwrap_or_default();
        if worlds.is_empty() {
            b.notes.insert(hit.id, ("Data Packs werden pro Welt installiert. Erstelle zuerst eine Welt in dieser Instanz.".into(), true));
        } else {
            self.dialog = Some(Dialog::PickWorld(hit, worlds, 0));
        }
    }

    // ----- Seite -----
    pub(super) fn page_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let Some(mut b) = self.browse.take() else { return };
        let installed: HashSet<String> = self.detail.as_ref().map(|d| d.items.iter().filter_map(|i| i.project_id.clone()).collect()).unwrap_or_default();

        let mut close = false;
        let mut search = false;
        let mut install: Option<Hit> = None;
        let mut open: Option<String> = None;
        let mut view: Option<Hit> = None;
        let mut back = false;
        let mut switch: Option<String> = None;
        let mut dialog = false;

        if let Some(t) = b.edited {
            if t.elapsed() >= Duration::from_millis(350) { search = true; b.page = 0; } else { ctx.request_repaint_after(Duration::from_millis(100)); }
        }

        if b.proj.is_some() {
            let done = b.proj.as_ref().map_or(false, |p| installed.contains(&p.hit.id) || b.done.contains(&p.hit.id)) && b.ty != PType::DataPack;
            ui::edge_scroll(ui, egui::ScrollArea::vertical().id_source("proj-scroll").auto_shrink([false, false]), |ui| {
                self.project_ui(ui, ctx, &pal, &mut b, done, &mut install, &mut open, &mut back, &mut switch, &mut dialog);
            });
        } else {
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        if b.scroll_top { area = area.vertical_scroll_offset(0.0); b.scroll_top = false; }
        ui::edge_scroll(ui, area, |ui| {
            ui.add_space(20.0);
            if back_link(ui, &pal, &format!("{} · INHALT", b.inst_name.to_uppercase())).clicked() { close = true; }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(b.ty.title()).font(display_bold(30.0)).color(pal.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    egui::Frame::none().fill(pal.ov(0.06)).rounding(Rounding::same(10.0)).inner_margin(egui::Margin::symmetric(10.0, 4.0)).show(ui, |ui| {
                        ui.label(RichText::new(b.ty.badge(&b.mc)).font(display(10.0)).color(pal.muted));
                    });
                });
            });
            ui.add_space(12.0);

            egui::Frame::none().fill(pal.ov(0.04)).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(4.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for t in PType::ALL {
                        if seg_button(ui, &pal, t.tab(), b.ty == t).clicked() && b.ty != t {
                            b.ty = t; b.page = 0; b.hits.clear(); b.total = 0; search = true;
                        }
                    }
                });
            });
            ui.add_space(12.0);

            ui.horizontal(|ui| {
                let w = ui.available_width() - 10.0 - 220.0;
                let before = b.query.clone();
                search_box(ui, &pal, &mut b.query, b.ty.placeholder(), w);
                if b.query != before { b.edited = Some(std::time::Instant::now()); }
                let sort_items: Vec<String> = modhub::SORTS.iter().map(|(_, l)| l.to_string()).collect();
                if let Some(i) = ui::combo(ui, &pal, "mr-sort", 210.0, 40.0, &sort_items[b.sort], &sort_items, b.sort) { b.sort = i; b.page = 0; search = true; }
            });
            ui.add_space(14.0);

            if let Some(e) = &b.error {
                ui.label(RichText::new("Die Suche hat nicht geklappt.").font(body(22.0)).color(pal.text2));
                ui.label(RichText::new(e).font(body(16.0)).color(pal.muted));
                if ui::pill_button(ui, &pal, "NOCHMAL VERSUCHEN", vec2(220.0, 36.0), 12.0).clicked() { search = true; }
            } else if b.hits.is_empty() {
                ui.label(RichText::new(if b.loading { "Suche läuft …" } else { b.ty.none() }).font(body(20.0)).color(pal.muted));
            } else {
                for h in &b.hits {
                    self.hit_row(ui, ctx, &pal, &b, h, installed.contains(&h.id) && b.ty != PType::DataPack, &mut install, &mut view);
                    ui.add_space(8.0);
                }
                let pages = b.total.div_ceil(modhub::PAGE);
                if pages > 1 {
                    let mut go: Option<u64> = None;
                    self.pager(ui, &pal, b.page, pages, &mut go);
                    if let Some(p) = go { b.page = p; b.scroll_top = true; search = true; }
                }
            }
            ui.add_space(30.0);
        });
        }

        if let Some(url) = open { crate::util::open_url(&url); }
        if back { if b.proj.as_ref().map_or(false, |p| p.direct) { close = true; } else { b.proj = None; } }
        if let Some(h) = view {
            self.spawn_project(ctx, &h.id, &b.mc, b.ty);
            b.proj = Some(ProjView { hit: h, direct: false, tab: 0, data: None, blocks: vec![], vers: None, logs: vec![], zoom: None, have: Default::default() });
        }
        let ty = b.ty;
        let had_action = install.is_some() || search;
        let switch_pid = b.proj.as_ref().map(|p| p.hit.id.clone());
        let target = if dialog { b.proj.as_ref().map(|p| (b.inst.clone(), p.hit.id.clone(), p.hit.title.clone(), p.hit.icon.clone())) } else { None };
        self.browse = Some(b);
        if let Some((inst, pid, title, icon)) = target { self.open_switch(ctx, &inst, &pid, ty, title, icon); }
        if close { self.close_browse(ctx); return; }
        if let Some(h) = install {
            if ty == PType::DataPack { self.browse_ask_world(h); } else { self.browse_install(ctx, &h, None); }
        }
        if let (Some(version), Some(pid)) = (switch, switch_pid) { self.browse_switch(ctx, pid, version); }
        if search { self.browse_search(ctx); }
        if close || had_action { ctx.request_repaint(); }
    }

    fn pager(&self, ui: &mut egui::Ui, pal: &Palette, cur: u64, pages: u64, go: &mut Option<u64>) {
        let (lo, hi) = if cur < 3 { (0, (pages - 1).min(4)) }
            else if cur + 4 > pages { (pages.saturating_sub(5), pages - 1) }
            else { (cur - 2, (cur + 2).min(pages - 1)) };
        let mut nums: Vec<Option<u64>> = vec![];
        let mut last: Option<u64> = None;
        for p in 0..pages {
            if p == 0 || p == pages - 1 || (p >= lo && p <= hi) {
                if let Some(l) = last { if p - l > 1 { nums.push(None); } }
                nums.push(Some(p));
                last = Some(p);
            }
        }
        let total_w = (nums.len() as f32 + 2.0) * 44.0;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - total_w) / 2.0).max(0.0));
            if cur > 0 && ui::pill_button_icon(ui, pal, Icon::Left, "", vec2(36.0, 34.0), 12.0).clicked() { *go = Some(cur - 1); }
            for n in &nums {
                match n {
                    None => { ui.label(RichText::new("…").font(body(20.0)).color(pal.muted)); }
                    Some(p) if *p == cur => { ui::green_button(ui, pal, &(p + 1).to_string(), vec2(36.0, 34.0), 12.0, true); }
                    Some(p) => { if ui::pill_button(ui, pal, &(p + 1).to_string(), vec2(36.0, 34.0), 12.0).clicked() { *go = Some(*p); } }
                }
            }
            if cur + 1 < pages && ui::pill_button(ui, pal, ">", vec2(36.0, 34.0), 12.0).clicked() { *go = Some(cur + 1); }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn hit_row(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, b: &Browse, h: &Hit, installed: bool, install: &mut Option<Hit>, view: &mut Option<Hit>) {
        let busy = b.installing.contains(&h.id);
        let done = installed || b.done.contains(&h.id);
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::click());
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect(rect, Rounding::same(12.0), if row.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(1.0_f32, if row.hovered() { pal.ov(0.18) } else { pal.line() }));
        if row.clicked() { *view = Some(h.clone()); }
        let inner = rect.shrink(14.0);
        let tile = Rect::from_min_size(pos2(inner.left(), inner.center().y - 52.0), vec2(104.0, 104.0));
        self.paint_thumb(ui, ctx, tile, h.icon.as_deref(), 12.0);

        let right_w = 240.0;
        let right_rect = Rect::from_min_max(pos2(inner.right() - right_w, inner.top() + 2.0), inner.right_bottom());
        let mid_rect = Rect::from_min_max(pos2(tile.right() + 16.0, inner.top() + 2.0), pos2(right_rect.left() - 14.0, inner.bottom()));

        // Mitte: Titel, Besitzer, Beschreibung, Tags
        let mut mid = ui.child_ui(mid_rect, Layout::top_down(Align::Min));
        mid.style_mut().interaction.selectable_labels = false;
        mid.spacing_mut().item_spacing = vec2(8.0, 7.0);
        mid.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&h.title).font(body(28.0)).color(pal.text)));
            ui.label(RichText::new("von").font(body(19.0)).color(pal.muted));
            // Profilbilder werden in der Suche bewusst nicht angezeigt – nur der Name.
            let name: &str = b.owners.get(&h.id).map(|(n, _)| n.as_str()).unwrap_or(h.author.as_str());
            ui.label(RichText::new(name).font(body(20.0)).color(pal.text2));
        });
        trunc(&mut mid, RichText::new(&h.description).font(body(20.0)).color(pal.text2));
        if let Some((note, err)) = b.notes.get(&h.id) {
            mid.label(RichText::new(note).font(body(19.0)).color(if *err { pal.err_text } else { pal.green }));
        }
        mid.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            let loaders: Vec<&str> = if b.ty == PType::Mod { h.categories.iter().map(|s| s.as_str()).filter(|c| loader_info(c).is_some()).collect() } else { vec![] };
            let topics: Vec<&String> = h.categories.iter().filter(|c| loader_info(c).is_none() && !["minecraft", "datapack", "iris", "optifine", "vanilla"].contains(&c.as_str())).collect();
            if b.ty == PType::Mod { tag(ui, pal, env_label(h), pal.text2); }
            for c in topics.iter().take(2) { tag(ui, pal, &category_de(c), pal.text2); }
            if topics.len() > 2 { tag(ui, pal, &format!("+{}", topics.len() - 2), pal.muted); }
            for c in loaders.iter().take(2) { if let Some((n, col)) = loader_info(c) { tag(ui, pal, n, col); } }
            if loaders.len() > 2 { tag(ui, pal, &format!("+{}", loaders.len() - 2), pal.muted); }
        });

        // Rechts: Installieren, Zahlen, Zeit
        let mut right = ui.child_ui(right_rect, Layout::top_down(Align::Max));
        right.style_mut().interaction.selectable_labels = false;
        right.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if busy {
            ui::green_button(&mut right, pal, "LÄDT …", vec2(180.0, 36.0), 12.0, false);
        } else if done {
            let (r, _) = right.allocate_exact_size(vec2(180.0, 36.0), Sense::hover());
            right.painter().rect(r, Rounding::same(10.0), Color32::TRANSPARENT, Stroke::new(1.0_f32, pal.green));
            let g = right.painter().layout_no_wrap("INSTALLIERT".to_string(), display_bold(12.0), pal.green);
            let total = g.size().x + 22.0;
            let x0 = r.center().x - total / 2.0;
            ui::icon(right.painter(), Icon::Check, Rect::from_center_size(pos2(x0 + 7.0, r.center().y), vec2(14.0, 14.0)), pal.green);
            right.painter().galley(pos2(x0 + 22.0, r.center().y - g.size().y / 2.0), g, pal.green);
        } else if ui::button_icon(&mut right, pal.green, pal.green_hover, Icon::Plus, "INSTALLIEREN", vec2(180.0, 36.0), 12.0).clicked() {
            *install = Some(h.clone());
        }
        right.allocate_ui_with_layout(vec2(right_w, 26.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            ui.label(RichText::new(fmt_count(h.follows)).font(body(20.0)).color(pal.text2));
            let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
            draw_heart(ui.painter(), r, pal.text2);
            ui.add_space(12.0);
            ui.label(RichText::new(fmt_count(h.downloads)).font(body(20.0)).color(pal.text2));
            let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
            draw_download(ui.painter(), r, pal.text2);
        });
        right.allocate_ui_with_layout(vec2(right_w, 26.0), Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
            ui.label(RichText::new(rel_long(h.updated)).font(body(19.0)).color(pal.muted));
            let (r, _) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::hover());
            draw_clock(ui.painter(), r, pal.muted);
        });
    }
}

fn heart_points(r: Rect) -> Vec<egui::Pos2> {
    let c = r.center();
    let k = r.width() * 0.92 / 32.0;
    (0..=96).map(|i| {
        let t = i as f32 / 96.0 * std::f32::consts::TAU;
        let x = 16.0 * t.sin().powi(3);
        let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
        pos2(c.x + x * k, c.y - (y + 2.5) * k)
    }).collect()
}

pub(super) fn draw_heart(p: &egui::Painter, r: Rect, col: Color32) {
    p.add(egui::Shape::line(heart_points(r), Stroke::new(1.7_f32, col)));
}

/// Ausgefülltes Herz. Fächer aus Dreiecken, weil die Form oben eingekerbt (nicht konvex) ist.
pub(super) fn fill_heart(p: &egui::Painter, r: Rect, col: Color32) {
    let pts = heart_points(r);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(r.center(), col);
    for q in &pts { mesh.colored_vertex(*q, col); }
    for i in 1..pts.len() as u32 { mesh.add_triangle(0, i, i + 1); }
    p.add(egui::Shape::mesh(mesh));
    // Umriss glättet den Rand
    draw_heart(p, r, col);
}

fn draw_download(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    let c = r.center();
    p.line_segment([pos2(c.x, r.top() + 1.0), pos2(c.x, c.y + 2.0)], s);
    p.line_segment([pos2(c.x - 3.5, c.y - 1.5), pos2(c.x, c.y + 2.0)], s);
    p.line_segment([pos2(c.x + 3.5, c.y - 1.5), pos2(c.x, c.y + 2.0)], s);
    p.line_segment([pos2(r.left() + 1.5, r.bottom() - 1.5), pos2(r.right() - 1.5, r.bottom() - 1.5)], s);
}

fn draw_clock(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.3_f32, col);
    let c = r.center();
    p.circle_stroke(c, r.width() / 2.0 - 1.0, s);
    p.line_segment([c, pos2(c.x, c.y - 3.5)], s);
    p.line_segment([c, pos2(c.x + 2.5, c.y + 1.0)], s);
}
