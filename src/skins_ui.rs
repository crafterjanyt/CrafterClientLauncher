//! Skins: Bibliothek, Suche, Dialoge und die 3D-Figur (Etappe 3). Untermodul von `app`, damit es auf den App-Zustand zugreifen kann.
use super::*;
use crate::defaultskins::{load_defaults, DefaultSkin};
use crate::skin3d::{self, SkinTex, Viewer};
use crate::skinsearch::{self, Found};
use crate::skinstore::{check_png, SkinEntry};
use eframe::egui::epaint::Mesh;

pub struct SkinItem { pub entry: SkinEntry, pub tex: Option<SkinTex> }
pub struct DefItem { pub skin: DefaultSkin, pub tex: Option<SkinTex> }

pub enum Card { Loading, Ready { found: Found, tex: Option<SkinTex> }, Failed(String) }

#[derive(PartialEq, Clone, Copy)]
pub enum SkinsView { Library, Search }

#[derive(PartialEq, Clone, Copy)]
pub enum SearchTab { Catalog, Players }

pub enum Pic { Loading, Ready(TextureHandle), Failed }

/// Zustand des Mosaicary-Katalogs
pub struct MosaicState {
    pub q: String, pub q_edit: Option<Instant>, pub q_applied: String,
    pub arms: usize, pub category: usize, pub sort: usize,
    pub tags: Vec<String>, pub all_tags: bool, pub tag_search: String, pub tag_list: Vec<(String, u64)>,
    pub items: Vec<crate::mosaicary::MSkin>, pub next: Option<String>, pub total: u64,
    pub loading: bool, pub error: Option<String>, pub req: u64, pub started: bool,
    pub pics: HashMap<String, Pic>, pub pic_tx: Option<Sender<String>>, pub busy: HashSet<String>,
}

impl MosaicState {
    fn new() -> Self {
        Self { q: String::new(), q_edit: None, q_applied: String::new(), arms: 0, category: 0, sort: 0, tags: vec![], all_tags: false,
            tag_search: String::new(), tag_list: vec![], items: vec![], next: None, total: 0, loading: false, error: None, req: 0,
            started: false, pics: HashMap::new(), pic_tx: None, busy: HashSet::new() }
    }
}

const ARMS: [(&str, Option<&str>); 3] = [("Alle Armstile", None), ("Breit", Some("classic")), ("Schmal", Some("slim"))];
const CATS: [(&str, Option<&str>); 5] = [("Alle Kategorien", None), ("Mädchen", Some("girls")), ("Jungs", Some("boys")), ("Figuren", Some("characters")), ("Kreaturen", Some("creatures"))];
const SORTS: [(&str, &str); 3] = [("Neueste", "new"), ("Beliebt", "popular"), ("Meiste Downloads", "downloads")];

pub struct AddDlg { pub name: String, pub model: String, pub png: Vec<u8>, pub tex: Option<SkinTex> }
pub struct CapeOpt { pub id: String, pub png: Vec<u8>, pub tile: Option<TextureHandle> }
pub struct EditDlg {
    pub id: String, pub name: String, pub model: String,
    pub png: Option<Vec<u8>>, pub cur_png: Vec<u8>, pub tex: Option<SkinTex>,
    pub capes: Vec<CapeOpt>, pub cape_sel: Option<String>, pub cape_orig: Option<String>,
    pub confirm_delete: bool, pub viewer: Viewer,
}

pub struct SkinsState {
    pub items: Vec<SkinItem>,
    pub selected: Option<String>,
    pub defaults: Vec<DefItem>,
    pub viewer: Viewer,
    pub home_viewer: Viewer,
    /// Namensschild der Startseite (Text, Logo, fertige Textur), wird nur bei geändertem Namen neu erzeugt
    home_tag: Option<(String, bool, std::rc::Rc<crate::mctag::Tag>)>,
    pub back: bool,
    pub view: SkinsView,
    pub collapse_saved: bool,
    pub collapse_def: bool,
    pub q: String,
    pub q_edit: Option<Instant>,
    pub suggested: Vec<String>,
    pub known: Vec<String>,
    pub requested: HashSet<String>,
    pub cards: HashMap<String, Card>,
    pub search_tx: Option<Sender<String>>,
    pub add: Option<AddDlg>,
    pub edit: Option<EditDlg>,
    pub search_error: Option<String>,
    pub view_tex: Option<SkinTex>,
    pub capes_checked: bool,
    pub tab: SearchTab,
    pub m: MosaicState,
}

impl SkinsState {
    /// Namensschild für die Startseite (gemerkt, solange Text und Logo gleich bleiben)
    pub fn home_tag(&mut self, text: &str, logo: bool) -> std::rc::Rc<crate::mctag::Tag> {
        if let Some((t, b, tag)) = &self.home_tag { if t == text && *b == logo { return tag.clone(); } }
        let tag = std::rc::Rc::new(crate::mctag::Tag::new(text, logo));
        self.home_tag = Some((text.to_string(), logo, tag.clone()));
        tag
    }

    pub fn new() -> Self {
        Self {
            items: vec![], selected: None, defaults: vec![], viewer: Viewer::new(-28.0, 12.0), home_viewer: Viewer::new(-28.0, 12.0), home_tag: None,
            back: false, view: SkinsView::Library, collapse_saved: false, collapse_def: false, q: String::new(), q_edit: None,
            suggested: vec![], known: vec![], requested: HashSet::new(), cards: HashMap::new(), search_tx: None, add: None, edit: None, search_error: None, view_tex: None, capes_checked: false, tab: SearchTab::Catalog, m: MosaicState::new(),
        }
    }
}

/// Armstil aus dem Bild erraten: Bei schmalen Armen (Alex-Stil) ist die letzte Spalte des Arms durchsichtig.
fn detect_model(png: &[u8]) -> String {
    if let Ok(img) = image::load_from_memory(png) {
        let img = img.to_rgba8();
        let s = img.width() / 64;
        if s > 0 && img.height() == img.width() {
            let clear = (20 * s..32 * s).all(|y| img.get_pixel(55 * s, y)[3] == 0);
            if clear { return "slim".into(); }
        }
    }
    "classic".into()
}

fn model_label(m: &str) -> &'static str { if m == "slim" { "Schmal" } else { "Breit" } }

fn dashed_rect(p: &egui::Painter, r: Rect, stroke: Stroke) {
    let (dash, gap) = (6.0, 5.0);
    let seg = |a: egui::Pos2, b: egui::Pos2| {
        let len = (b - a).length();
        let dir = (b - a) / len;
        let mut t = 0.0;
        while t < len { p.line_segment([a + dir * t, a + dir * (t + dash).min(len)], stroke); t += dash + gap; }
    };
    seg(r.left_top(), r.right_top()); seg(r.right_top(), r.right_bottom());
    seg(r.right_bottom(), r.left_bottom()); seg(r.left_bottom(), r.left_top());
}

/// Weicher Schatten unter der Figur
fn shadow(p: &egui::Painter, c: egui::Pos2, rx: f32, ry: f32, alpha: f32) {
    let n = 40;
    let mut m = Mesh::default();
    m.colored_vertex(c, crate::theme::with_alpha(0, 0, 0, (alpha * 255.0) as u8));
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.colored_vertex(c + vec2(a.cos() * rx, a.sin() * ry), crate::theme::with_alpha(0, 0, 0, 0));
    }
    for i in 0..n as u32 { m.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32); }
    p.add(egui::Shape::mesh(m));
}

impl App {
    // ---------- Daten ----------
    pub(super) fn refresh_skins(&mut self, ctx: &egui::Context) {
        let (sel, list) = self.skin_store.list();
        self.skins.selected = sel;
        self.skins.items = list.into_iter().map(|e| {
            let tex = self.skin_store.read_png(&e.id).and_then(|p| SkinTex::new(ctx, &format!("skin-{}", e.id), &p, &e.model));
            SkinItem { entry: e, tex }
        }).collect();
        self.rebuild_view_tex(ctx);
    }

    fn load_default_skins(&mut self, ctx: &egui::Context) {
        let gd = paths::game_dir();
        self.skins.defaults = load_defaults(&gd.join(".internal").join("default-skins"), &gd).into_iter().map(|d| {
            let tex = SkinTex::new(ctx, &format!("def-{}", d.key), &d.png, &d.model);
            DefItem { skin: d, tex }
        }).collect();
        self.rebuild_view_tex(ctx);
    }

    /// Figur für die großen Vorschauen: gewählter Skin (sonst Steve) mit der aktiven Mojang-Cape des Kontos.
    pub(super) fn rebuild_view_tex(&mut self, ctx: &egui::Context) {
        let chosen = self.skins.selected.as_ref().and_then(|s| self.skins.items.iter().find(|i| &i.entry.id == s))
            .and_then(|i| self.skin_store.read_png(&i.entry.id).map(|p| (p, i.entry.model.clone())));
        let src = chosen.or_else(|| {
            let d = self.skins.defaults.iter().find(|d| d.skin.key == "steve").or(self.skins.defaults.first())?;
            Some((d.skin.png.clone(), d.skin.model.clone()))
        });
        // Eine gewählte Client-Cape überschreibt die Mojang-Cape (wie im Spiel mit CrafterClient)
        let client_cape = self.selected_cape_strip();
        let mojang = self.acc.active_account().and_then(|a| self.cape_store.active_png(&a.uuid));
        // Gewählte Wings (aus dem Tab COSMETICS > WINGS) erscheinen auch hier
        let wings = self.wing_store.selected_asset();
        self.skins.view_tex = src.and_then(|(p, m)| SkinTex::new(ctx, "view", &p, &m)).map(|t| match &client_cape {
            Some((png, frames, _)) => t.with_cape_strip(Some(png), *frames),
            None => t.with_cape(mojang.as_deref()),
        }.with_wings(wings.as_ref()));
    }

    /// Mojang-Capes im Hintergrund neu laden (braucht die gespeicherte Online-Anmeldung)
    pub(super) fn refresh_capes_bg(&mut self, ctx: &egui::Context) {
        let Some(acc) = self.acc.active_account().cloned() else { return };
        if !self.vault.has(&acc.uuid) { return; }
        let (tx, ctx, vault, capes) = (self.tx.clone(), ctx.clone(), self.vault.clone(), self.cape_store.clone());
        std::thread::spawn(move || {
            let r = (|| -> anyhow::Result<()> {
                let rt = vault.get(&acc.uuid).ok_or_else(|| anyhow::anyhow!("keine Anmeldung"))?;
                let s = msauth::refresh_session(&rt)?;
                vault.set(&acc.uuid, &s.refresh_token);
                capes.save_from_profile(&s.profile)
            })();
            if r.is_ok() { let _ = tx.send(Msg::CapesChanged); }
            ctx.request_repaint();
        });
    }

    /// Aktive Mojang-Cape ändern (None = ausblenden)
    pub(super) fn apply_cape(&mut self, ctx: &egui::Context, id: Option<String>) {
        let Some(acc) = self.acc.active_account().cloned() else { return };
        if !self.vault.has(&acc.uuid) { self.say("Die Cape lässt sich nur mit gespeicherter Online-Anmeldung ändern. Melde dich im Konto-Menü neu an.", true); return; }
        let (tx, ctx, vault, capes) = (self.tx.clone(), ctx.clone(), self.vault.clone(), self.cape_store.clone());
        std::thread::spawn(move || {
            let r = (|| -> anyhow::Result<()> {
                let rt = vault.get(&acc.uuid).ok_or_else(|| anyhow::anyhow!("keine Anmeldung"))?;
                let s = msauth::refresh_session(&rt)?;
                vault.set(&acc.uuid, &s.refresh_token);
                crate::mcservices::set_active_cape(&s.mc_token, id.as_deref())?;
                capes.set_active_local(&acc.uuid, id.as_deref());
                Ok(())
            })();
            match r {
                Ok(()) => { let _ = tx.send(Msg::CapesChanged); }
                Err(e) => { let _ = tx.send(Msg::Warn(format!("Cape konnte nicht geändert werden: {e}"))); }
            }
            ctx.request_repaint();
        });
    }

    /// Name auf dem Schild über der Figur
    pub(super) fn tag_name(&self) -> Option<String> { self.acc.active_account().map(|a| a.name.clone()) }

    /// Den gewählten Skin zum Minecraft-Konto hochladen, damit ihn alle Spieler sehen (wirft nie; Probleme werden als Hinweis gezeigt).
    pub(super) fn push_selected_skin(&mut self, ctx: &egui::Context) {
        if !self.settings.upload_skin { return; }
        let Some(acc) = self.acc.active_account().cloned() else { return }; // ohne Microsoft-Konto gibt es nichts hochzuladen
        let Some(sel) = self.skin_store.get_selected() else { return };
        if !self.vault.has(&acc.uuid) {
            self.say("Der Skin gilt nur im Launcher: Für dein Konto ist keine Online-Anmeldung gespeichert. Melde dich im Konto-Menü neu an, damit andere ihn sehen.", true);
            return;
        }
        if !crate::mcservices::uploadable(&sel.bytes) {
            self.say("Dieser Skin ist ein HD-Skin. Mojang nimmt nur 64×64 Pixel an, deshalb sehen andere Spieler ihn nicht (im Launcher und mit CrafterClient schon).", true);
            return;
        }
        let (tx, ctx, vault, accounts) = (self.tx.clone(), ctx.clone(), self.vault.clone(), self.accounts.clone());
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<()> {
                let rt = vault.get(&acc.uuid).ok_or_else(|| anyhow::anyhow!("Keine Anmeldung gespeichert."))?;
                let s = msauth::refresh_session(&rt)?;
                vault.set(&acc.uuid, &s.refresh_token);
                crate::mcservices::upload_skin(&s.mc_token, &sel.bytes, &sel.model)?;
                accounts.cache_skin(&acc.uuid, &sel.bytes);
                accounts.update(&acc.uuid, None, Some(&sel.model));
                Ok(())
            })();
            match res {
                Ok(()) => { let _ = tx.send(Msg::AccountsChanged); }
                Err(e) => { let _ = tx.send(Msg::Warn(format!("Skin ist im Launcher gewählt, konnte aber nicht zu Minecraft hochgeladen werden: {e}"))); }
            }
            ctx.request_repaint();
        });
    }

    fn use_skin_bytes(&mut self, ctx: &egui::Context, name: &str, model: &str, source: &str, png: &[u8], select: bool) -> bool {
        match self.skin_store.add(name, model, source, png, select) {
            Ok(_) => { self.refresh_skins(ctx); if select { self.push_selected_skin(ctx); } true }
            Err(e) => { self.say(e.to_string(), true); false }
        }
    }

    fn open_add_dialog(&mut self, ctx: &egui::Context, name: String, png: Vec<u8>) {
        if let Err(e) = check_png(&png) { self.say(e.to_string(), true); return; }
        let model = detect_model(&png);
        let tex = SkinTex::new(ctx, "skin-add", &png, &model);
        self.skins.add = Some(AddDlg { name, model, png, tex });
    }

    fn pick_png(&self) -> Option<(String, Vec<u8>)> {
        let f = rfd::FileDialog::new().set_title("Skin-Datei auswählen").add_filter("Skin (PNG)", &["png"]).pick_file()?;
        let name = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Some((name, std::fs::read(&f).ok()?))
    }

    // ---------- Mosaicary-Katalog ----------
    fn mosaic_query(&self) -> crate::mosaicary::Query {
        let m = &self.skins.m;
        crate::mosaicary::Query {
            q: m.q_applied.clone(), arms: ARMS[m.arms].1.map(String::from), category: CATS[m.category].1.map(String::from),
            sort: SORTS[m.sort].1.into(), tags: m.tags.clone(), all_tags: m.all_tags,
        }
    }

    /// Neue Frage: Liste leeren und erste Seite holen (ältere Antworten werden über `req` verworfen)
    fn mosaic_reload(&mut self, ctx: &egui::Context) {
        let url = crate::mosaicary::list_url(&self.mosaic_query());
        let m = &mut self.skins.m;
        m.req += 1;
        m.items.clear(); m.next = None; m.total = 0; m.error = None; m.loading = true;
        let (req, tx, ctx) = (m.req, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = crate::mosaicary::fetch_page(&url).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MosaicPage { req, append: false, res });
            ctx.request_repaint();
        });
    }

    /// Nächste Seite (`next` unverändert übernehmen), immer nur eine Anfrage gleichzeitig
    fn mosaic_more(&mut self, ctx: &egui::Context) {
        let m = &mut self.skins.m;
        let Some(url) = m.next.clone() else { return };
        if m.loading { return; }
        m.loading = true;
        let (req, tx, ctx) = (m.req, self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = crate::mosaicary::fetch_page(&url).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MosaicPage { req, append: true, res });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_mosaic_page(&mut self, req: u64, append: bool, res: Result<crate::mosaicary::Page, String>) {
        let m = &mut self.skins.m;
        if req != m.req { return; } // Antwort auf eine ältere Frage
        m.loading = false;
        match res {
            Ok(p) => { m.total = p.total; m.next = p.next; if append { m.items.extend(p.skins); } else { m.items = p.skins; } m.error = None; }
            Err(e) => { m.error = Some(e); if !append { m.items.clear(); } }
        }
    }

    fn mosaic_load_tags(&mut self, ctx: &egui::Context) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || { let _ = tx.send(Msg::MosaicTags(crate::mosaicary::fetch_tags().map_err(|e| e.to_string()))); ctx.request_repaint(); });
    }

    /// Bild anfordern (vier Arbeiter, jede Adresse nur einmal; Bilder bleiben dauerhaft auf der Platte)
    fn request_pic(&mut self, ctx: &egui::Context, url: &str) {
        if self.skins.m.pics.contains_key(url) { return; }
        self.skins.m.pics.insert(url.to_string(), Pic::Loading);
        if self.skins.m.pic_tx.is_none() {
            let (qtx, qrx) = channel::<String>();
            let qrx = std::sync::Arc::new(Mutex::new(qrx));
            for _ in 0..4 {
                let (qrx, tx, ctx) = (qrx.clone(), self.tx.clone(), ctx.clone());
                std::thread::spawn(move || loop {
                    let url = match qrx.lock().unwrap().recv() { Ok(u) => u, Err(_) => return };
                    let r = crate::mosaicary::fetch_picture(&url).map_err(|e| e.to_string());
                    let _ = tx.send(Msg::MosaicPic(url, r));
                    ctx.request_repaint();
                });
            }
            self.skins.m.pic_tx = Some(qtx);
        }
        if let Some(t) = &self.skins.m.pic_tx { let _ = t.send(url.to_string()); }
    }

    pub(super) fn on_mosaic_pic(&mut self, ctx: &egui::Context, url: String, r: Result<Vec<u8>, String>) {
        let pic = match r.ok().and_then(|b| image::load_from_memory(&b).ok()) {
            Some(img) => {
                let img = img.to_rgba8();
                Pic::Ready(ctx.load_texture(format!("m-{}", url.len()), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), TextureOptions::LINEAR))
            }
            None => Pic::Failed,
        };
        self.skins.m.pics.insert(url, pic);
    }

    /// Skin-Datei erst jetzt laden (zählt bei Mosaicary als Download)
    fn mosaic_apply(&mut self, ctx: &egui::Context, skin: crate::mosaicary::MSkin, select: bool) {
        if !self.skins.m.busy.insert(skin.id.clone()) { return; }
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = crate::mosaicary::download_png(&skin).map_err(|e| e.to_string());
            let _ = tx.send(Msg::MosaicPng { skin, select, res });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_mosaic_png(&mut self, ctx: &egui::Context, skin: crate::mosaicary::MSkin, select: bool, res: Result<Vec<u8>, String>) {
        self.skins.m.busy.remove(&skin.id);
        match res {
            Err(e) => self.say(e, true),
            Ok(png) => match self.skin_store.add(&skin.name, &skin.arms, "mosaicary", &png, select) {
                Ok(id) => {
                    // Zeichner und Lizenz merken (viele Lizenzen verlangen die Nennung des Zeichners)
                    let _ = self.skin_store.set_meta(&id, "mosaicary", serde_json::json!({ "id": skin.id, "author": skin.author, "license": skin.license, "page": skin.page }));
                    self.refresh_skins(ctx);
                    if select { self.push_selected_skin(ctx); } else { self.say(format!("„{}“ gespeichert.", skin.name), false); }
                }
                Err(e) => self.say(e.to_string(), true),
            },
        }
    }

    /// Katalog-Reiter: Suche, Filter, Tags, Namensnennung, Karten mit unendlichem Scrollen
    fn catalog_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        #[cfg(debug_assertions)]
        if !self.skins.m.started && std::env::var("CL_MOSAIC_DEMO").is_ok() {
            // Nur in Debug-Builds: Platzhalterdaten, um die Oberfläche ohne Netz zu prüfen
            self.skins.m.started = true;
            self.skins.m.total = 4321;
            self.skins.m.next = Some("https://mosaicary.com/api/skins?page=2".into());
            for i in 0..18u32 {
                let url = format!("https://mosaicary.com/demo/{i}.png");
                let mut px = vec![Color32::TRANSPARENT; 256 * 256];
                for y in 0..256usize { for x in 0..256usize {
                    let (cx, cy) = (x as i32 - 128, y as i32 - 128);
                    let body = (cx.abs() < 36 && cy > -20 && cy < 60) || (cx.abs() < 30 && cy > -80 && cy <= -20);
                    if body { px[y * 256 + x] = Color32::from_rgb((60 + i * 11 % 180) as u8, (90 + i * 23 % 150) as u8, (200 - i * 9 % 120) as u8); }
                } }
                self.skins.m.pics.insert(url.clone(), Pic::Ready(ctx.load_texture(format!("demo{i}"), egui::ColorImage { size: [256, 256], pixels: px }, TextureOptions::LINEAR)));
                self.skins.m.items.push(crate::mosaicary::MSkin { id: format!("Demo{i:08}"), name: format!("Blue hoodie {i}"), by: if i % 4 == 3 { None } else { Some("Someone".into()) },
                    picture: url, arms: "classic".into(), png: String::new(), page: String::new(), license: Some("cc-by".into()), author: Some("Someone".into()) });
            }
        }
        if !self.skins.m.started {
            self.skins.m.started = true;
            self.mosaic_reload(ctx);
            self.mosaic_load_tags(ctx);
        }
        let banner = crate::mosaicary::banner_url(pal.light);
        if !self.skins.m.items.iter().any(|i| i.id.starts_with("Demo")) { self.request_pic(ctx, &banner); }

        // Suche (nach ca. 300 ms Pause)
        let before = self.skins.m.q.clone();
        let te = ui.add_sized([ui.available_width(), 40.0], egui::TextEdit::singleline(&mut self.skins.m.q)
            .hint_text(RichText::new("Skins suchen, z. B. hoodie, Name oder Zeichner …").color(pal.muted)).margin(vec2(38.0, 8.0)));
        ui::icon(ui.painter(), Icon::Search, Rect::from_center_size(pos2(te.rect.left() + 20.0, te.rect.center().y), vec2(18.0, 18.0)), pal.muted);
        if self.skins.m.q != before { self.skins.m.q_edit = Some(Instant::now()); }
        if self.skins.m.q != self.skins.m.q_applied {
            match self.skins.m.q_edit {
                Some(t) if t.elapsed() >= Duration::from_millis(300) => { self.skins.m.q_applied = self.skins.m.q.clone(); self.skins.m.q_edit = None; self.mosaic_reload(ctx); }
                _ => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }

        // Filter
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            let m = &mut self.skins.m;
            let arms: Vec<String> = ARMS.iter().map(|a| a.0.to_string()).collect();
            if let Some(i) = ui::combo(ui, &pal, "m-arms", 150.0, 30.0, &arms[m.arms], &arms, m.arms) { m.arms = i; changed = true; }
            let cats: Vec<String> = CATS.iter().map(|a| a.0.to_string()).collect();
            if let Some(i) = ui::combo(ui, &pal, "m-cat", 170.0, 30.0, &cats[m.category], &cats, m.category) { m.category = i; changed = true; }
            let sorts: Vec<String> = SORTS.iter().map(|a| format!("Sortieren: {}", a.0)).collect();
            if let Some(i) = ui::combo(ui, &pal, "m-sort", 220.0, 30.0, &sorts[m.sort], &sorts, m.sort) { m.sort = i; changed = true; }
            // Tags: Dropdown mit eigener Suche (es gibt hunderte)
            let (r, resp) = ui.allocate_exact_size(vec2(150.0, 30.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(r, Rounding::same(8.0), if resp.hovered() { pal.pill_hover } else { pal.pill });
            ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, if m.tags.is_empty() { "Tags".to_string() } else { format!("Tags ({})", m.tags.len()) }, body(20.0), pal.text);
            ui::icon(ui.painter(), Icon::Down, Rect::from_center_size(r.right_center() - vec2(16.0, 0.0), vec2(14.0, 14.0)), pal.text);
            let pid = ui.make_persistent_id("m-tags");
            if resp.clicked() { ui.memory_mut(|mem| mem.toggle_popup(pid)); }
            egui::popup_below_widget(ui, pid, &resp, |ui| {
                ui.set_min_width(260.0);
                ui.add(egui::TextEdit::singleline(&mut m.tag_search).hint_text(RichText::new("Tag suchen …").color(pal.muted)).desired_width(240.0));
                let needle = m.tag_search.to_lowercase();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    if m.tag_list.is_empty() { ui.label(RichText::new("Tags werden geladen …").color(pal.muted)); }
                    for (tag, count) in m.tag_list.clone().iter().filter(|(t, _)| needle.is_empty() || t.to_lowercase().contains(&needle)).take(80) {
                        let on = m.tags.contains(tag);
                        if ui.selectable_label(on, format!("{tag}  ({count})")).clicked() {
                            if on { m.tags.retain(|t| t != tag); } else if m.tags.len() < 10 { m.tags.push(tag.clone()); }
                            changed = true;
                        }
                    }
                });
            });
        });
        if !self.skins.m.tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let m = &mut self.skins.m;
                for t in m.tags.clone() {
                    let g = ui.painter().layout_no_wrap(format!("{t}  ×"), body(18.0), pal.text);
                    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(20.0, 8.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect_filled(r, Rounding::same(12.0), if resp.hovered() { pal.pill_hover } else { pal.sel });
                    ui.painter().galley(r.center() - g.size() / 2.0, g, pal.text);
                    if resp.clicked() { m.tags.retain(|x| x != &t); changed = true; }
                }
                if m.tags.len() > 1 { if ui.checkbox(&mut m.all_tags, "alle Tags müssen passen").changed() { changed = true; } }
            });
        }
        if changed { self.mosaic_reload(ctx); }

        // Namensnennung: Banner einmal über den Karten
        ui.add_space(4.0);
        let link = |ui: &mut egui::Ui, tex: Option<&TextureHandle>| {
            if let Some(t) = tex {
                let w = ui.available_width().min(364.0);
                let (r, resp) = ui.allocate_exact_size(vec2(w, w * 90.0 / 728.0), Sense::click());
                ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
            } else {
                ui.add(egui::Label::new(RichText::new("Katalog von Mosaicary  ↗").font(body(20.0)).color(pal.accent_text)).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked()
            }
        };
        let banner_tex = match self.skins.m.pics.get(&banner) { Some(Pic::Ready(t)) => Some(t.clone()), _ => None };
        if link(ui, banner_tex.as_ref()) { crate::util::open_url(crate::mosaicary::CREDIT_LINK); }
        ui.add_space(6.0);

        // Zustand / Karten
        if let Some(e) = self.skins.m.error.clone() {
            ui.label(RichText::new(e).font(body(19.0)).color(pal.err_text));
            if ui::pill_button(ui, &pal, "ERNEUT VERSUCHEN", vec2(200.0, 36.0), 12.0).clicked() { self.mosaic_reload(ctx); }
            return;
        }
        if self.skins.m.items.is_empty() {
            ui.label(RichText::new(if self.skins.m.loading { "Skins werden geladen …" } else { "Keine Skins gefunden." }).font(body(20.0)).color(pal.muted));
            return;
        }
        ui.label(RichText::new(format!("{} Skins", self.skins.m.total)).font(body(18.0)).color(pal.muted));
        ui.add_space(4.0);
        let gap = 12.0;
        let cols = (((ui.available_width() - 14.0) + gap) / (178.0 + gap)).floor().max(2.0) as usize;
        let cw = ((ui.available_width() - 14.0) - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = cw + 156.0;
        enum Act { Use(crate::mosaicary::MSkin), Add(crate::mosaicary::MSkin) }
        let mut acts: Vec<Act> = vec![];
        let items = self.skins.m.items.clone();
        for row in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for it in row {
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::hover());
                    ui.painter().rect(rect, Rounding::same(12.0), pal.card(), Stroke::new(1.0_f32, pal.line()));
                    let pic = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(cw - 16.0, cw - 16.0));
                    match self.skins.m.pics.get(&it.picture) {
                        Some(Pic::Ready(t)) => { ui.painter().image(t.id(), pic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                        Some(Pic::Failed) => { ui.painter().text(pic.center(), Align2::CENTER_CENTER, "kein Bild", body(18.0), pal.muted); }
                        _ => { ui.painter().text(pic.center(), Align2::CENTER_CENTER, "…", body(24.0), pal.muted); }
                    }
                    let tp = ui.painter().with_clip_rect(Rect::from_min_max(pos2(rect.left() + 8.0, pic.bottom()), pos2(rect.right() - 8.0, rect.bottom())));
                    tp.text(pos2(rect.center().x, pic.bottom() + 16.0), Align2::CENTER_CENTER, &it.name, body(22.0), pal.text);
                    if let Some(by) = &it.by { tp.text(pos2(rect.center().x, pic.bottom() + 38.0), Align2::CENTER_CENTER, by, body(17.0), pal.muted); }
                    let busy = self.skins.m.busy.contains(&it.id);
                    let bw = rect.width() - 20.0;
                    let r1 = Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 82.0), vec2(bw, 34.0));
                    let r2 = Rect::from_min_size(pos2(rect.left() + 10.0, rect.bottom() - 42.0), vec2(bw, 34.0));
                    let b1 = ui.put(r1, |ui: &mut egui::Ui| ui::green_button(ui, &pal, if busy { "LÄDT …" } else { "VERWENDEN" }, r1.size(), 11.0, !busy));
                    if b1.clicked() { acts.push(Act::Use(it.clone())); }
                    let b2 = ui.put(r2, |ui: &mut egui::Ui| ui::pill_button(ui, &pal, "HINZUFÜGEN", r2.size(), 11.0));
                    if b2.clicked() && !busy { acts.push(Act::Add(it.clone())); }
                    let tip = format!("{}{}{}", it.name, it.author.as_ref().map(|a| format!(" · von {a}")).unwrap_or_default(), it.license.as_ref().map(|l| format!(" · Lizenz: {l}")).unwrap_or_default());
                    resp.on_hover_text(tip);
                }
            });
            ui.add_space(gap - 8.0);
        }
        if self.skins.m.loading { ui.label(RichText::new("Weitere Skins werden geladen …").font(body(18.0)).color(pal.muted)); }
        for it in &items { if !it.id.starts_with("Demo") { self.request_pic(ctx, &it.picture); } }
        for a in acts { match a { Act::Use(s) => self.mosaic_apply(ctx, s, true), Act::Add(s) => self.mosaic_apply(ctx, s, false) } }
    }

    // ---------- Suche im Hintergrund ----------
    fn request_player(&mut self, ctx: &egui::Context, name: &str) {
        let key = name.to_lowercase();
        if self.skins.requested.contains(&key) { return; }
        self.skins.requested.insert(key.clone());
        self.skins.cards.insert(key, Card::Loading);
        if self.skins.search_tx.is_none() {
            let (qtx, qrx) = channel::<String>();
            let (tx, ctx2, search) = (self.tx.clone(), ctx.clone(), self.skin_search.clone());
            // ein Arbeiter, damit die Abfragen nacheinander laufen (Mojang erlaubt nur wenige pro Minute)
            std::thread::spawn(move || {
                for n in qrx {
                    let r = search.find(&n).map_err(|e| format!("{e:#}"));
                    let _ = tx.send(Msg::SkinFound(n.to_lowercase(), r));
                    ctx2.request_repaint();
                }
            });
            self.skins.search_tx = Some(qtx);
        }
        if let Some(t) = &self.skins.search_tx { let _ = t.send(name.to_string()); }
    }

    pub(super) fn on_skin_found(&mut self, ctx: &egui::Context, key: String, r: Result<Found, String>) {
        match r {
            Ok(f) => {
                let tex = SkinTex::new(ctx, &format!("found-{key}"), &f.png, &f.model);
                self.skins.cards.insert(key, Card::Ready { found: f, tex });
                self.skins.known = self.skin_search.known();
            }
            Err(e) => { self.skins.cards.insert(key, Card::Failed(e)); }
        }
    }

    // ---------- Seite ----------
    pub(super) fn page_skins(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.skins.defaults.is_empty() { self.load_default_skins(ctx); }
        if !self.skins.capes_checked { self.skins.capes_checked = true; self.refresh_capes_bg(ctx); }
        // Dateien auf das Fenster ziehen
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            let name = f.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| f.name.trim_end_matches(".png").to_string());
            let bytes = f.bytes.as_ref().map(|b| b.to_vec()).or_else(|| f.path.as_ref().and_then(|p| std::fs::read(p).ok()));
            if let Some(b) = bytes { self.open_add_dialog(ctx, name, b); break; }
        }
        match self.skins.view {
            SkinsView::Library => self.skins_library(ui, ctx),
            SkinsView::Search => self.skins_search(ui, ctx),
        }
        self.skin_dialogs(ctx);
    }

    /// Eine Skin-Karte (Figur, Name, Armstil). Gibt die Antwort für Klicks zurück.
    fn skin_card(&self, ui: &mut egui::Ui, w: f32, tex: Option<&SkinTex>, name: &str, key: &str, selected: bool, h: f32) -> (egui::Response, bool) {
        let pal = &self.pal;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let fill = if selected { pal.sel } else if resp.hovered() { pal.ov(0.07) } else { pal.card() };
        ui.painter().rect(rect, Rounding::same(4.0), fill, Stroke::new(if selected { 1.8_f32 } else { 1.0_f32 }, if selected { pal.accent_text } else { pal.line() }));
        let fig = Rect::from_min_max(rect.min + vec2(6.0, 12.0), pos2(rect.right() - 6.0, rect.bottom() - 60.0));
        if let Some(t) = tex { skin3d::draw_static(&ui.painter().with_clip_rect(rect), fig, t, -22.0, 10.0); }
        super::cosmetics_ui::card_name(&ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())), rect, name, body(19.0), pal.text);
        let hb = Rect::from_min_size(pos2(rect.right() - 32.0, rect.top() + 4.0), vec2(28.0, 28.0));
        let hr = ui.interact(hb, ui.id().with(("fav", key)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Favorit");
        ui.painter().rect_filled(hb, Rounding::same(4.0), Color32::from_black_alpha(if hr.hovered() { 170 } else { 110 }));
        if self.cos.favs.contains(key) { super::hub_ui::fill_heart(ui.painter(), hb.shrink(6.0), Color32::from_rgb(235, 80, 100)); }
        else { super::hub_ui::draw_heart(ui.painter(), hb.shrink(6.0), Color32::WHITE); }
        (resp, hr.clicked())
    }

    fn section_header(&mut self, ui: &mut egui::Ui, title: &str, collapsed: bool) -> bool {
        let pal = self.pal.clone();
        let (r, resp) = ui.allocate_exact_size(vec2(260.0, 30.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        ui::icon(ui.painter(), if collapsed { Icon::Down } else { Icon::Up }, Rect::from_center_size(r.left_center() + vec2(8.0, 0.0), vec2(16.0, 16.0)), pal.muted);
        ui.painter().text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, title, display_bold(13.0), pal.text2);
        resp.clicked()
    }

    fn skins_library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.cos.loaded { self.refresh_cosmetics(ctx); } // Favoriten laden
        let pal = self.pal.clone();
        let avail = ui.available_size();
        ui.add_space(26.0);
        ui::heading(ui, &pal, "SKINS");
        ui.add_space(8.0);
        let body_h = (avail.y - 74.0).max(300.0);
        let anim_on = self.prefs.skin_anim;
        let left_w = (avail.x * 0.32).clamp(300.0, 360.0);
        enum Act { Select(String), SelectDefault(usize), Add, Edit, Search, Folder }
        let mut acts: Vec<Act> = vec![];

        let mut toggle_fav: Option<String> = None;
        ui.horizontal_top(|ui| {
            let row_top = ui.cursor().min.y;
            // ---- links: Vorschau im Kasten ----
            ui.allocate_ui_with_layout(vec2(left_w, body_h), Layout::top_down(Align::Center), |ui| {
                // Kasten beginnt bündig mit den oberen Buttons, die Unterkante bleibt wie bisher
                let box_h = (body_h - 8.0).clamp(380.0, 600.0 + self.cos.skin_top);
                let frame = Rect::from_min_size(ui.cursor().min, vec2(left_w, box_h));
                ui.painter().rect(frame, Rounding::same(14.0), pal.card(), Stroke::new(1.0_f32, pal.line()));
                ui.add_space(8.0);
                let (rect, _) = ui.allocate_exact_size(vec2(left_w, box_h - 132.0 + ui.spacing().item_spacing.y), Sense::hover());
                if let (Some(t), Some((f, ms))) = (self.skins.view_tex.as_ref(), self.selected_cape_anim_pub()) { t.set_cape_frame(super::cosmetics_ui::frame_at(crate::ui::anim_time(ctx), f, ms)); }
                if let Some(t) = self.skins.view_tex.as_ref() {
                    self.skins.viewer.fixed_size = true;
                    self.skins.viewer.show(ui, egui::Id::new("skins-viewer"), rect, t, anim_on, super::cosmetics_ui::preview_dist(self.cos.zoom, rect.height()));
                }
                super::cosmetics_ui::zoom_buttons(ui, &pal, frame, &mut self.cos.zoom);
                if ui::pill_button_icon(ui, &pal, Icon::Rotate, "VORDER-/RÜCKSEITE", vec2(214.0, 38.0), 11.0).clicked() {
                    self.skins.back = !self.skins.back;
                    self.skins.viewer.target = Some(if self.skins.back { 152.0 } else { -28.0 });
                }
                if ui::pill_button_icon(ui, &pal, Icon::Brush, "SKIN BEARBEITEN", vec2(214.0, 38.0), 11.0).clicked() { acts.push(Act::Edit); }
            });

            // ---- rechts: Bibliothek ----
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let full = ui.available_width() - 14.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for (n, label) in ["ALLE", "EIGENE", "FAVORITEN", "STANDARD"].into_iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(label.len() as f32 * 9.0 + 26.0, 36.0), Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        let on = self.cos.skin_cat == n as u8;
                        ui.painter().rect(r, Rounding::same(4.0), if on { pal.sel } else if resp.hovered() { pal.pill_hover } else { pal.card() }, Stroke::new(if on { 1.6_f32 } else { 1.0_f32 }, if on { pal.accent_text } else { pal.line() }));
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, display_bold(10.0), if on { pal.text } else { pal.text2 });
                        if resp.clicked() { self.cos.skin_cat = n as u8; }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    super::detail_ui::search_box(ui, &pal, &mut self.cos.skin_query, "Skins suchen …", if full >= 620.0 { full - 340.0 } else { full });
                    if ui::green_button(ui, &pal, "SKINS DURCHSUCHEN", vec2(230.0, 36.0), 11.0, true).clicked() { acts.push(Act::Search); }
                    if ui::pill_button(ui, &pal, "ORDNER", vec2(92.0, 36.0), 11.0).clicked() { acts.push(Act::Folder); }
                });
                ui.add_space(10.0);
                let top = ui.cursor().min.y - row_top;
                if (top - self.cos.skin_top).abs() > 0.5 { self.cos.skin_top = top; ctx.request_repaint(); }

                ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(body_h - top), |ui| {
                    enum Tile { Add, Saved(usize), Def(usize) }
                    let cat = self.cos.skin_cat;
                    let q = self.cos.skin_query.to_lowercase();
                    let mut tiles: Vec<Tile> = vec![];
                    if q.is_empty() && cat <= 1 { tiles.push(Tile::Add); }
                    for (i, it) in self.skins.items.iter().enumerate() {
                        let fav = self.cos.favs.contains(&format!("skin-{}", it.entry.id));
                        if it.entry.source != "default" && (cat <= 1 || (cat == 2 && fav)) && it.entry.name.to_lowercase().contains(&q) { tiles.push(Tile::Saved(i)); }
                    }
                    for (i, d) in self.skins.defaults.iter().enumerate() {
                        let fav = self.cos.favs.contains(&format!("skindef-{}", d.skin.name));
                        if (cat == 0 || cat == 3 || (cat == 2 && fav)) && d.skin.name.to_lowercase().contains(&q) { tiles.push(Tile::Def(i)); }
                    }
                    if tiles.is_empty() { ui.label(RichText::new("Hier ist noch nichts drin.").font(body(19.0)).color(pal.muted)); }

                    let gap = 12.0;
                    let cols = ((full + gap) / (148.0 + gap)).floor().max(2.0) as usize;
                    let cw = (full - gap * (cols as f32 - 1.0)) / cols as f32;
                    let ch = cw * 1.6;
                    for row in tiles.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for t in row {
                                match t {
                                    Tile::Add => {
                                        let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                        ui.painter().rect(r, Rounding::same(4.0), if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(1.0_f32, pal.line()));
                                        ui::icon(ui.painter(), Icon::Plus, Rect::from_center_size(r.center() - vec2(0.0, 30.0), vec2(32.0, 32.0)), pal.text);
                                        ui.painter().text(pos2(r.center().x, r.bottom() - 38.0), Align2::CENTER_CENTER, "Hochladen", body(20.0), pal.text);
                                        ui.painter().text(pos2(r.center().x, r.bottom() - 18.0), Align2::CENTER_CENTER, "PNG", body(15.0), pal.muted);
                                        if resp.clicked() { acts.push(Act::Add); }
                                    }
                                    Tile::Saved(i) => {
                                        let it = &self.skins.items[*i];
                                        let key = format!("skin-{}", it.entry.id);
                                        let sel = self.skins.selected.as_deref() == Some(&it.entry.id);
                                        let (resp, fav) = self.skin_card(ui, cw, it.tex.as_ref(), &it.entry.name, &key, sel, ch);
                                        if fav { toggle_fav = Some(key); } else if resp.clicked() { acts.push(Act::Select(it.entry.id.clone())); }
                                    }
                                    Tile::Def(i) => {
                                        let d = &self.skins.defaults[*i];
                                        let key = format!("skindef-{}", d.skin.name);
                                        // in Benutzung, wenn der gewählte Skin dieselbe Datei ist
                                        let sel = self.skins.items.iter().any(|it| Some(&it.entry.id) == self.skins.selected.as_ref()
                                            && it.entry.sha256.as_deref() == Some(&crate::skinstore::sha256_hex(&d.skin.png)));
                                        let (resp, fav) = self.skin_card(ui, cw, d.tex.as_ref(), &d.skin.name, &key, sel, ch);
                                        if fav { toggle_fav = Some(key); } else if resp.clicked() { acts.push(Act::SelectDefault(*i)); }
                                    }
                                }
                            }
                        });
                        ui.add_space(gap - 8.0);
                    }
                    ui.add_space(24.0);
                });
            });
        });
        if let Some(id) = toggle_fav {
            if !self.cos.favs.remove(&id) { self.cos.favs.insert(id); }
            if let Err(e) = crate::util::write_json(&super::cosmetics_ui::favorites_file(), &serde_json::json!(self.cos.favs)) { self.say(e.to_string(), true); }
        }

        for a in acts {
            match a {
                Act::Select(id) => { match self.skin_store.select(&id) { Ok(()) => { self.refresh_skins(ctx); self.push_selected_skin(ctx); } Err(e) => self.say(e.to_string(), true) } }
                Act::SelectDefault(i) => { let d = self.skins.defaults[i].skin.clone(); self.use_skin_bytes(ctx, &d.name, &d.model, "default", &d.png, true); }
                Act::Add => { if let Some((n, b)) = self.pick_png() { self.open_add_dialog(ctx, n, b); } }
                Act::Edit => {
                    if let Some(it) = self.skins.selected.as_ref().and_then(|s| self.skins.items.iter().find(|i| &i.entry.id == s)) {
                        let (id, name, model) = (it.entry.id.clone(), it.entry.name.clone(), it.entry.model.clone());
                        let cur_png = self.skin_store.read_png(&id).unwrap_or_default();
                        let (mut capes, mut orig) = (vec![], None);
                        if let Some(acc) = self.acc.active_account() {
                            for c in self.cape_store.list(&acc.uuid) {
                                let Some(png) = self.cape_store.png(&acc.uuid, &c.id) else { continue };
                                let tile = cape_tile(ctx, &c.id, &png);
                                if c.active { orig = Some(c.id.clone()); }
                                capes.push(CapeOpt { id: c.id, png, tile });
                            }
                        }
                        let mut d = EditDlg { id, name, model, png: None, cur_png, tex: None, capes, cape_sel: orig.clone(), cape_orig: orig, confirm_delete: false, viewer: { let mut v = Viewer::new(158.0, 8.0); v.neutral = true; v } };
                        Self::edit_rebuild(ctx, &mut d);
                        self.skins.edit = Some(d);
                        self.refresh_capes_bg(ctx);
                    } else { self.say("Wähle zuerst einen gespeicherten Skin aus.", false); }
                }
                Act::Search => {
                    self.skins.view = SkinsView::Search;
                    self.skins.known = self.skin_search.known();
                    if self.skins.suggested.is_empty() {
                        let (tx, ctx2) = (self.tx.clone(), ctx.clone());
                        std::thread::spawn(move || { let _ = tx.send(Msg::SkinSuggested(skinsearch::suggested())); ctx2.request_repaint(); });
                    }
                }
                Act::Folder => open_path(self.skin_store.dir()),
            }
        }
    }

    fn skins_search(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let out = ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            ui.add_space(22.0);
            let (r, resp) = ui.allocate_exact_size(vec2(120.0, 24.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            ui::icon(ui.painter(), Icon::Left, Rect::from_center_size(r.left_center() + vec2(8.0, 0.0), vec2(14.0, 14.0)), pal.muted);
            ui.painter().text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, "SKINS", display(12.0), pal.muted);
            if resp.clicked() { self.skins.view = SkinsView::Library; }
            ui.add_space(8.0);
            ui::heading(ui, &pal, "SKINS DURCHSUCHEN");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (t, label) in [(SearchTab::Catalog, "KATALOG"), (SearchTab::Players, "SPIELER")] {
                    let on = self.skins.tab == t;
                    let (r, resp) = ui.allocate_exact_size(vec2(130.0, 34.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect_filled(r, Rounding::same(7.0), if on { pal.green } else if resp.hovered() { pal.pill_hover } else { pal.pill });
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, display_bold(11.0), Color32::WHITE);
                    if resp.clicked() { self.skins.tab = t; }
                }
            });
            ui.add_space(8.0);
            if self.skins.tab == SearchTab::Catalog { self.catalog_ui(ui, ctx); return; }
            let before = self.skins.q.clone();
            let te = ui.add_sized([ui.available_width(), 40.0], egui::TextEdit::singleline(&mut self.skins.q)
                .hint_text(RichText::new("Name oder Namensteil suchen, z. B. basti …").color(pal.muted)).margin(vec2(38.0, 8.0)));
            let sr = te.rect;
            ui::icon(ui.painter(), Icon::Search, Rect::from_center_size(pos2(sr.left() + 20.0, sr.center().y), vec2(18.0, 18.0)), pal.muted);
            if self.skins.q != before { self.skins.q_edit = Some(Instant::now()); self.skins.search_error = None; }
            ui.add(egui::Label::new(RichText::new("Tippe einen Namen oder Namensteil. Gefunden werden Spieler aus der CrafterClient-Liste und frühere Suchen. Ein ganzer, genauer Minecraft-Name wird direkt bei Mojang gesucht.").font(body(18.0)).color(pal.muted)).wrap(true));
            ui.add_space(8.0);

            let q = self.skins.q.trim().to_string();
            // Namen, die gezeigt werden: Treffer aus Liste + früheren Suchen, dazu der genaue Name (nach kurzer Pause)
            let mut names: Vec<String> = vec![];
            let ql = q.to_lowercase();
            for n in self.skins.suggested.iter().chain(self.skins.known.iter()) {
                if (ql.is_empty() || n.to_lowercase().contains(&ql)) && !names.iter().any(|x| x.eq_ignore_ascii_case(n)) { names.push(n.clone()); }
            }
            names.truncate(28);
            let idle = self.skins.q_edit.map(|t| t.elapsed().as_millis() > 600).unwrap_or(true);
            let exact = skinsearch::name_ok(&q) && q.len() >= 3;
            if exact && !names.iter().any(|x| x.eq_ignore_ascii_case(&q)) && idle { names.insert(0, q.clone()); }
            if self.skins.q_edit.is_some() && !idle { ctx.request_repaint_after(Duration::from_millis(200)); }
            for n in names.clone() { self.request_player(ctx, &n); }

            ui.label(RichText::new(if q.is_empty() { "VORGESCHLAGEN" } else { "ERGEBNISSE" }).font(body(26.0)).color(pal.text2));
            ui.add_space(6.0);

            let gap = 12.0;
            let cols = (((ui.available_width() - 14.0) + gap) / (178.0 + gap)).floor().max(2.0) as usize;
            let cw = ((ui.available_width() - 14.0) - gap * (cols as f32 - 1.0)) / cols as f32;
            let in_use_sha = self.skins.selected.as_ref().and_then(|s| self.skins.items.iter().find(|i| &i.entry.id == s)).and_then(|i| i.entry.sha256.clone());
            enum Act { Use(Found), Add(Found) }
            let mut acts: Vec<Act> = vec![];
            let mut shown = 0;
            for row in names.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for n in row {
                        let key = n.to_lowercase();
                        match self.skins.cards.get(&key) {
                            Some(Card::Ready { found, tex }) => {
                                shown += 1;
                                let (rect, _) = ui.allocate_exact_size(vec2(cw, 404.0), Sense::hover());
                                ui.painter().rect(rect, Rounding::same(12.0), pal.card(), Stroke::new(1.0_f32, pal.line()));
                                let fig = Rect::from_min_max(rect.min + vec2(6.0, 12.0), pos2(rect.right() - 6.0, rect.bottom() - 138.0));
                                if let Some(t) = tex { skin3d::draw_static(&ui.painter().with_clip_rect(rect), fig, t, -22.0, 10.0); }
                                ui.painter().text(pos2(rect.center().x, rect.bottom() - 118.0), Align2::CENTER_CENTER, &found.name, body(22.0), pal.text);
                                ui.painter().text(pos2(rect.center().x, rect.bottom() - 96.0), Align2::CENTER_CENTER, model_label(&found.model), body(17.0), pal.muted);
                                let bw = rect.width() - 24.0;
                                let used = in_use_sha.as_deref() == Some(&found.sha256);
                                let r1 = Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 82.0), vec2(bw, 34.0));
                                let r2 = Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 40.0), vec2(bw, 34.0));
                                if used {
                                    ui.painter().text(r1.center(), Align2::CENTER_CENTER, "IN BENUTZUNG", display(9.0), pal.muted);
                                } else {
                                    let b1 = ui.put(r1, |ui: &mut egui::Ui| ui::green_button(ui, &pal, "VERWENDEN", r1.size(), 11.0, true));
                                    if b1.clicked() { acts.push(Act::Use(found.clone())); }
                                    let b2 = ui.put(r2, |ui: &mut egui::Ui| ui::pill_button(ui, &pal, "HINZUFÜGEN", r2.size(), 11.0));
                                    if b2.clicked() { acts.push(Act::Add(found.clone())); }
                                }
                            }
                            Some(Card::Loading) => {
                                shown += 1;
                                let (rect, _) = ui.allocate_exact_size(vec2(cw, 404.0), Sense::hover());
                                ui.painter().rect(rect, Rounding::same(12.0), pal.card(), Stroke::new(1.0_f32, pal.line()));
                                ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{n} …"), body(19.0), pal.muted);
                            }
                            _ => {}
                        }
                    }
                });
                ui.add_space(gap - 8.0);
            }
            if shown == 0 && !q.is_empty() && idle {
                let msg = if let Some(Card::Failed(e)) = self.skins.cards.get(&ql) { e.clone() } else if exact { "Suche läuft …".to_string() } else { "Keine Treffer. Gib einen ganzen Minecraft-Namen ein, um direkt bei Mojang zu suchen.".to_string() };
                ui.label(RichText::new(msg).font(body(19.0)).color(pal.err_text));
            }
            ui.add_space(24.0);

            for a in acts {
                match a {
                    Act::Use(f) => { self.use_skin_bytes(ctx, &f.name, &f.model, "manual", &f.png, true); }
                    Act::Add(f) => { if self.use_skin_bytes(ctx, &f.name, &f.model, "manual", &f.png, false) { self.say(format!("„{}“ gespeichert.", f.name), false); } }
                }
            }
        });
        // Unendliches Scrollen: nahe am Ende die nächste Seite holen (`next`), immer nur eine Anfrage
        if self.skins.tab == SearchTab::Catalog {
            let near_end = out.state.offset.y + out.inner_rect.height() >= out.content_size.y - 500.0;
            if near_end && self.skins.m.next.is_some() && !self.skins.m.loading && self.skins.m.error.is_none() { self.mosaic_more(ctx); }
        }
    }

    fn edit_rebuild(ctx: &egui::Context, d: &mut EditDlg) {
        let png = d.png.as_deref().unwrap_or(&d.cur_png);
        let cape = d.cape_sel.as_ref().and_then(|id| d.capes.iter().find(|c| &c.id == id)).map(|c| c.png.clone());
        d.tex = SkinTex::new(ctx, "skin-edit", png, &d.model).map(|t| t.with_cape(cape.as_deref()));
    }

    /// „Skin bearbeiten“: Vorschau mit Cape links; Textur, Armstil, Name, Mojang-Cape, Löschen rechts.
    fn edit_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.skins.edit.take() else { return };
        let pal = self.pal.clone();
        // Hintergrund abdunkeln und Klicks darunter abfangen
        egui::Area::new(egui::Id::new("edit-dim")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.allocate_rect(r, Sense::click());
            ui.painter().rect_filled(r, 0.0, crate::theme::with_alpha(0, 0, 0, 150));
        });
        // Klick daneben darf die Abdunkelung nicht vor den Dialog holen
        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::new("skin-edit")));
        enum A { Save, Delete, Replace }
        let mut act: Option<A> = None;
        let mut keep = true;
        let mut changed = false;
        egui::Window::new("skin-edit").title_bar(false).resizable(false).collapsible(false).fixed_size([760.0, 548.0]).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::none().fill(pal.surface).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(26.0)))
            .show(ctx, |ui| {
            ui.label(RichText::new("SKIN BEARBEITEN").font(display_bold(13.0)).color(pal.text));
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                // links: Vorschau (mit Cape, drehbar)
                let (panel, _) = ui.allocate_exact_size(vec2(300.0, 412.0), Sense::hover());
                ui.painter().rect_filled(panel, Rounding::same(14.0), Color32::from_black_alpha(55));
                let fig = Rect::from_min_max(panel.min + vec2(0.0, 14.0), panel.max - vec2(0.0, 14.0));
                shadow(ui.painter(), pos2(fig.center().x, fig.bottom() - fig.height() * 0.1), fig.width() * 0.24, 9.0, 0.5);
                if let Some(t) = d.tex.as_ref() { d.viewer.show(ui, egui::Id::new("edit-viewer"), fig, t, false, crate::skinmesh::CAM_DIST); }

                // rechts: Einstellungen
                ui.vertical(|ui| {
                    ui.set_width(380.0);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(RichText::new("TEXTUR").font(display(10.0)).color(pal.muted));
                    if ui::pill_button_icon(ui, &pal, Icon::Upload, "TEXTUR ERSETZEN", vec2(236.0, 40.0), 12.0).clicked() { act = Some(A::Replace); }
                    ui.add_space(4.0);
                    ui.label(RichText::new("ARMSTIL").font(display(10.0)).color(pal.muted));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 18.0;
                        if ui::radio(ui, &pal, d.model == "classic", "Breit").clicked() && d.model != "classic" { d.model = "classic".into(); changed = true; }
                        if ui::radio(ui, &pal, d.model == "slim", "Schmal").clicked() && d.model != "slim" { d.model = "slim".into(); changed = true; }
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new("NAME").font(display(10.0)).color(pal.muted));
                    ui.add_sized([380.0, 32.0], egui::TextEdit::singleline(&mut d.name).margin(vec2(10.0, 6.0)));
                    ui.add_space(4.0);
                    ui.label(RichText::new("MOJANG-CAPE").font(display(10.0)).color(pal.muted));
                    if self.acc.active_account().is_none() {
                        ui.add(egui::Label::new(RichText::new("Melde dich an, um deine Mojang-Capes zu sehen.").font(body(18.0)).color(pal.muted)).wrap(true));
                    } else {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            // „keine Cape“ + deine Capes
                            let tile = |ui: &mut egui::Ui, id: Option<&str>, t: Option<&TextureHandle>| {
                                let (r, resp) = ui.allocate_exact_size(vec2(52.0, 84.0), Sense::click());
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                let sel = d.cape_sel.as_deref() == id;
                                ui.painter().rect(r, Rounding::same(8.0), Color32::from_black_alpha(if resp.hovered() { 90 } else { 60 }), Stroke::new(if sel { 1.8_f32 } else { 1.0_f32 }, if sel { Color32::WHITE } else { pal.line() }));
                                match t {
                                    Some(t) => { ui.painter().image(t.id(), r.shrink2(vec2(6.0, 6.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                                    None => ui::icon(ui.painter(), Icon::Ban, Rect::from_center_size(r.center(), vec2(30.0, 30.0)), pal.muted),
                                }
                                if resp.clicked() { Some(id.map(String::from)) } else { None }
                            };
                            let mut picked: Option<Option<String>> = None;
                            if let Some(p) = tile(ui, None, None) { picked = Some(p); }
                            for c in &d.capes { if let Some(p) = tile(ui, Some(&c.id), c.tile.as_ref()) { picked = Some(p); } }
                            if let Some(p) = picked { if p != d.cape_sel { d.cape_sel = p; changed = true; } }
                        });
                    }
                    ui.add(egui::Label::new(RichText::new("Spieler ohne CrafterClient sehen diese Cape. Mit Client überschreibt deine Client-Cape (Tab COSMETICS) sie.").font(body(18.0)).color(pal.muted)).wrap(true));
                    ui.add_space(6.0);
                    let label = if d.confirm_delete { "WIRKLICH LÖSCHEN?" } else { "SKIN LÖSCHEN" };
                    if ui::button_icon(ui, pal.red, pal.red.gamma_multiply(1.25), Icon::Trash, label, vec2(190.0, 38.0), 12.0).clicked() {
                        if d.confirm_delete { act = Some(A::Delete); } else { d.confirm_delete = true; }
                    }
                });
            });
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::green_button(ui, &pal, "SKIN SPEICHERN", vec2(200.0, 40.0), 12.0, true).clicked() { act = Some(A::Save); }
                if ui::pill_button(ui, &pal, "ABBRECHEN", vec2(160.0, 40.0), 12.0).clicked() { keep = false; }
            });
        });
        if changed { Self::edit_rebuild(ctx, &mut d); }
        match act {
            Some(A::Replace) => {
                if let Some((_, b)) = self.pick_png() {
                    match check_png(&b) {
                        Ok(_) => { d.model = detect_model(&b); d.png = Some(b); Self::edit_rebuild(ctx, &mut d); }
                        Err(e) => self.say(e.to_string(), true),
                    }
                }
            }
            Some(A::Save) => {
                let was_selected = self.skins.selected.as_deref() == Some(&d.id);
                match self.skin_store.update(&d.id, Some(&d.name), Some(&d.model), d.png.as_deref()) {
                    Ok(()) => {
                        if d.cape_sel != d.cape_orig { self.apply_cape(ctx, d.cape_sel.clone()); }
                        self.refresh_skins(ctx);
                        if was_selected { self.push_selected_skin(ctx); }
                        keep = false;
                    }
                    Err(e) => self.say(e.to_string(), true),
                }
            }
            Some(A::Delete) => match self.skin_store.remove(&d.id) { Ok(()) => { self.refresh_skins(ctx); keep = false; } Err(e) => self.say(e.to_string(), true) },
            None => {}
        }
        if keep { self.skins.edit = Some(d); }
    }

    fn skin_dialogs(&mut self, ctx: &egui::Context) {
        let pal = self.pal.clone();
        // --- Hinzufügen ---
        if let Some(mut d) = self.skins.add.take() {
            let mut keep = true;
            let mut done = false;
            egui::Window::new(RichText::new("Skin hinzufügen").font(display_bold(14.0))).collapsible(false).resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(130.0, 200.0), Sense::hover());
                    if let Some(t) = &d.tex { skin3d::draw_static(ui.painter(), r, t, -22.0, 10.0); }
                    ui.vertical(|ui| {
                        ui.label(RichText::new("NAME").font(display(10.0)).color(pal.muted));
                        ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(240.0));
                        ui.add_space(6.0);
                        ui.label(RichText::new("ARMSTIL").font(display(10.0)).color(pal.muted));
                        let before = d.model.clone();
                        ui.horizontal(|ui| { ui.selectable_value(&mut d.model, "classic".to_string(), "Breit"); ui.selectable_value(&mut d.model, "slim".to_string(), "Schmal"); });
                        if d.model != before { d.tex = SkinTex::new(ctx, "skin-add", &d.png, &d.model); }
                    });
                });
                ui.horizontal(|ui| {
                    if ui::green_button(ui, &pal, "HINZUFÜGEN & VERWENDEN", vec2(240.0, 38.0), 11.0, true).clicked() { done = true; keep = false; }
                    if ui::pill_button(ui, &pal, "ABBRECHEN", vec2(150.0, 38.0), 11.0).clicked() { keep = false; }
                });
            });
            if done { let ok = self.use_skin_bytes(ctx, &d.name, &d.model, "manual", &d.png, true); if !ok { keep = true; } }
            if keep { self.skins.add = Some(d); }
        }
        self.edit_dialog(ctx);
        // Hinweis beim Ziehen einer Datei über das Fenster
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.tab == Tab::Skins {
            let r = ctx.screen_rect().shrink(14.0);
            egui::Area::new(egui::Id::new("drop-hint")).order(egui::Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
                ui.painter().rect_filled(r, Rounding::same(14.0), crate::theme::with_alpha(0, 0, 0, 150));
                dashed_rect(ui.painter(), r.shrink(6.0), Stroke::new(2.0_f32, pal.green));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "PNG HIER ABLEGEN", display_bold(20.0), Color32::WHITE);
            });
        }
    }
}

/// Kleines Vorschaubild einer Cape (Außenseite)
fn cape_tile(ctx: &egui::Context, id: &str, png: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let k = (img.width() / 64).max(1);
    if img.width() < 11 * k || img.height() < 17 * k { return None; }
    let crop = image::imageops::crop_imm(&img, k, k, 10 * k, 16 * k).to_image();
    Some(ctx.load_texture(format!("cape-tile-{id}"), egui::ColorImage::from_rgba_unmultiplied([crop.width() as usize, crop.height() as usize], crop.as_raw()), TextureOptions::NEAREST))
}
