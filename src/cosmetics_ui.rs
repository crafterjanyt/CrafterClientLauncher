//! Cosmetics-Seite: Capes (animiert), Vorschau an der 3D-Figur. Untermodul von `app`.
use super::*;
use crate::cosmetics::{self as C, CapeEntry};
use crate::skin3d::{SkinTex, Viewer};

#[derive(PartialEq, Clone, Copy)]
pub enum CosTab { Cape, Pet, Wings, Head }

/// `thumb` = Standbild der Karte (erstes Bild)
pub struct CapeItem { pub entry: CapeEntry, pub thumb: Option<TextureHandle>, pub tried: bool }

/// Bilder der Cape unter dem Mauszeiger. Wird erst beim Überfahren erzeugt und bleibt für die zuletzt
/// überfahrene Karte erhalten. `since` = seit wann die Maus darauf ist (`None` = gerade nicht).
pub struct HoverAnim { id: String, frames: Vec<TextureHandle>, since: Option<f64> }

pub struct CosEdit {
    pub id: String, pub name: String, pub frame_ms: u32, pub meta: (u32, u32, u32), pub official: bool, pub tags: Vec<&'static str>,
    pub png: Option<Vec<u8>>, pub frames: Option<Vec<TextureHandle>>, pub confirm_delete: bool,
}

pub struct CosState {
    pub tab: CosTab,
    pub items: Vec<CapeItem>,
    pub selected: Option<String>,
    pub preview_on: bool,
    pub hover: Option<HoverAnim>,
    pub open_own: bool, pub open_cc: bool, pub open_cr: bool,
    pub viewer: Viewer,
    pub view_tex: Option<SkinTex>,
    pub edit: Option<CosEdit>,
    pub wings: super::wings_ui::WingsState,
    pub loaded: bool,
}

impl CosState {
    pub fn new() -> Self {
        Self { tab: CosTab::Cape, items: vec![], selected: None, preview_on: true, hover: None, open_own: true, open_cc: true, open_cr: true,
            viewer: Viewer::new(150.0, 8.0), view_tex: None, edit: None, wings: super::wings_ui::WingsState { open_own: true, ..Default::default() }, loaded: false }
    }
}

/// Welches Bild eines Streifens gerade gezeigt wird
pub fn frame_at(time: f64, frames: u32, ms: u32) -> usize {
    if frames <= 1 { return 0; }
    ((time * 1000.0 / ms.max(1) as f64) as usize) % frames as usize
}

/// Höhe der Vorschaubilder in Pixeln (Breite = 10/16 davon)
const PREVIEW_H: u32 = 256;

/// Außenseite (Rückseite der Figur) eines Cape-Bilds, scharf auf Vorschaugröße gebracht
fn cape_face(img: &image::RgbaImage, i: u32) -> Option<image::RgbaImage> {
    let k = (img.width() / 64).max(1);
    let fh_src = img.width() / 2;
    if img.height() < (i + 1) * fh_src || img.width() < 11 * k { return None; }
    let crop = image::imageops::crop_imm(img, k, i * fh_src + k, 10 * k, 16 * k).to_image();
    let h = 16 * k;
    Some(if h < PREVIEW_H {
        // Pixel-Art: ganzzahlig und ohne Weichzeichnen vergrößern
        let m = PREVIEW_H.div_ceil(h);
        image::imageops::resize(&crop, 10 * k * m, h * m, image::imageops::FilterType::Nearest)
    } else if h > PREVIEW_H {
        image::imageops::resize(&crop, PREVIEW_H * 10 / 16, PREVIEW_H, image::imageops::FilterType::Lanczos3)
    } else { crop })
}

/// Die ersten `count` Bilder eines Cape-Streifens als einzelne Texturen (so gibt es keine Höhengrenze)
fn cape_textures(ctx: &egui::Context, png: &[u8], count: u32) -> Option<Vec<TextureHandle>> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    (0..count.max(1)).map(|i| {
        let face = cape_face(&img, i)?;
        let size = [face.width() as usize, face.height() as usize];
        Some(ctx.load_texture("cape-preview", egui::ColorImage::from_rgba_unmultiplied(size, face.as_raw()), TextureOptions::LINEAR))
    }).collect()
}

fn draw_cape(p: &egui::Painter, rect: Rect, tex: &TextureHandle) {
    p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Zeit bis zum nächsten Bild der Animation
pub(super) fn until_next_frame(time: f64, ms: u32) -> Duration {
    let ms = ms.max(1) as f64;
    Duration::from_secs_f64((ms - (time * 1000.0) % ms) / 1000.0)
}

fn pick_cape_files() -> Option<(String, Vec<u8>, Option<String>)> {
    let files = rfd::FileDialog::new().set_title("Cape-Datei auswählen (Bild, dazu optional die .mcmeta)")
        .add_filter("Cape (PNG, GIF, WebP, .mcmeta)", &["png", "gif", "webp", "mcmeta"]).pick_files()?;
    read_cape_files(&files)
}

fn read_cape_files(files: &[std::path::PathBuf]) -> Option<(String, Vec<u8>, Option<String>)> {
    let ext = |p: &std::path::PathBuf| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let img = files.iter().find(|p| matches!(ext(p).as_str(), "png" | "gif" | "webp"))?;
    let meta_pick = files.iter().find(|p| ext(p) == "mcmeta");
    // .mcmeta daneben (name.webp.mcmeta oder name.mcmeta) wird automatisch mitgelesen
    let mut cands: Vec<std::path::PathBuf> = vec![];
    if let Some(m) = meta_pick { cands.push(m.clone()); }
    let mut a = img.clone().into_os_string(); a.push(".mcmeta"); cands.push(a.into());
    cands.push(img.with_extension("mcmeta"));
    let mcmeta = cands.iter().find(|c| std::fs::metadata(c).map(|m| m.len() <= 64 * 1024).unwrap_or(false)).and_then(|c| std::fs::read_to_string(c).ok());
    let name = img.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Some((name, std::fs::read(img).ok()?, mcmeta))
}

impl App {
    pub(super) fn refresh_cosmetics(&mut self, ctx: &egui::Context) {
        let (sel, list) = self.cape_lib.list();
        self.cos.selected = sel;
        let old: HashMap<String, (CapeItem,)> = std::mem::take(&mut self.cos.items).into_iter().map(|i| (i.entry.id.clone(), (i,))).collect();
        self.cos.items = list.into_iter().map(|e| {
            // Bild nur neu bauen, wenn sich die Datei geändert hat
            match old.get(&e.id) {
                Some((o,)) if o.entry.sha == e.sha && o.entry.frames == e.frames && o.entry.width == e.width && o.entry.height == e.height && o.thumb.is_some() && e.official => CapeItem { entry: e, thumb: o.thumb.clone(), tried: true },
                _ => CapeItem { entry: e, thumb: None, tried: false },
            }
        }).collect();
        self.cos.hover = None;
        self.refresh_wings();
        self.cos.loaded = true;
        self.rebuild_view_tex(ctx);
        self.rebuild_cos_view(ctx);
    }

    /// Offizielle Capes im Hintergrund abgleichen
    pub(super) fn sync_official_bg(&self, ctx: &egui::Context) {
        let (tx, lib, ctx) = (self.tx.clone(), self.cape_lib.clone(), ctx.clone());
        std::thread::spawn(move || {
            if C::sync_official_from_web(&lib, config::CAPES_URL).is_ok() { let _ = tx.send(Msg::CosmeticsChanged); }
            ctx.request_repaint();
        });
    }

    /// Quelle der Figur (gewählter Skin oder Steve) mit der gewählten Client-Cape – für die große Vorschau hier
    fn rebuild_cos_view(&mut self, ctx: &egui::Context) {
        let src = self.skins.selected.as_ref().and_then(|s| self.skin_store.read_png(s).map(|p| (p, self.skins.items.iter().find(|i| &i.entry.id == s).map(|i| i.entry.model.clone()).unwrap_or_else(|| "classic".into()))))
            .or_else(|| { let d = self.skins.defaults.iter().find(|d| d.skin.key == "steve").or(self.skins.defaults.first())?; Some((d.skin.png.clone(), d.skin.model.clone())) });
        let cape = self.selected_cape_strip();
        self.cos.view_tex = src.and_then(|(p, m)| SkinTex::new(ctx, "cos-view", &p, &m))
            .map(|t| match &cape { Some((png, frames, _)) => t.with_cape_strip(Some(png), *frames), None => t }.with_wings(self.wing_store.selected_asset().as_ref()));
    }

    /// Bildzahl und Tempo der gewählten animierten Client-Cape (für die Figur auf Startseite/Skins)
    pub(super) fn selected_cape_anim(&self) -> Option<(u32, u32)> {
        let id = self.cos.selected.as_ref()?;
        let e = &self.cos.items.iter().find(|i| &i.entry.id == id)?.entry;
        (e.frames > 1).then_some((e.frames, e.frame_ms))
    }
    pub(super) fn selected_cape_anim_pub(&self) -> Option<(u32, u32)> { self.selected_cape_anim() }

    /// PNG-Streifen, Bildzahl und Tempo der gewählten Client-Cape
    pub(super) fn selected_cape_strip(&self) -> Option<(Vec<u8>, u32, u32)> {
        let id = self.cos.selected.as_ref()?;
        let it = self.cos.items.iter().find(|i| &i.entry.id == id)?;
        Some((self.cape_lib.read_png(&it.entry)?, it.entry.frames, it.entry.frame_ms))
    }

    fn cos_add_files(&mut self, ctx: &egui::Context, name: String, bytes: Vec<u8>, mcmeta: Option<String>) {
        match C::convert_upload(&bytes, mcmeta.as_deref()).and_then(|c| self.cape_lib.add(&name, &c.png, c.frame_ms, true)) {
            Ok(_) => { self.refresh_cosmetics(ctx); self.say("Cape hinzugefügt und ausgewählt.", false); }
            Err(e) => self.say(e.to_string(), true),
        }
    }

    pub(super) fn page_cosmetics(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        if !self.cos.loaded { self.refresh_cosmetics(ctx); }
        // Dateien auf das Fenster ziehen
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let paths: Vec<std::path::PathBuf> = dropped.iter().filter_map(|f| f.path.clone()).collect();
            if self.cos.tab == CosTab::Cape { if let Some((n, b, m)) = read_cape_files(&paths) { self.cos_add_files(ctx, n, b, m); } }
            else if self.cos.tab == CosTab::Wings && !paths.is_empty() { self.wings_drop(ctx, paths); }
        }
        let avail = ui.available_size();
        ui.add_space(26.0);
        ui::heading(ui, &pal, "COSMETICS");
        ui.add_space(8.0);
        let body_h = (avail.y - 74.0).max(300.0);
        let left_w = 300.0;
        enum Act { Select(Option<String>), Add, Folder, Edit, Tab(CosTab), Wing(super::wings_ui::WAct) }
        let mut acts: Vec<Act> = vec![];
        let now = crate::ui::anim_time(ctx);
        let tag_name = self.tag_name().unwrap_or_else(|| self.settings.player_name.clone()).to_uppercase();
        let anim_on = self.prefs.skin_anim;

        ui.horizontal_top(|ui| {
            // ---- links: Figur von hinten mit der gewählten Cape ----
            ui.allocate_ui_with_layout(vec2(left_w, body_h), Layout::top_down(Align::Center), |ui| {
                let g = ui.painter().layout_no_wrap(tag_name.clone(), display_bold(11.0), pal.text);
                let (tag, _) = ui.allocate_exact_size(g.size() + vec2(24.0, 16.0), Sense::hover());
                ui.painter().rect_filled(tag, Rounding::same(4.0), Color32::from_black_alpha(190));
                ui.painter().galley(tag.center() - g.size() / 2.0, g, Color32::WHITE);
                ui.add_space(6.0);
                let fig_h = (body_h - 250.0).clamp(220.0, 520.0);
                let (rect, _) = ui.allocate_exact_size(vec2(left_w, fig_h), Sense::hover());
                let sel_item = self.cos.selected.as_ref().and_then(|id| self.cos.items.iter().find(|i| &i.entry.id == id));
                if let Some(t) = self.cos.view_tex.as_ref() {
                    if let Some(it) = sel_item { t.set_cape_frame(frame_at(now, it.entry.frames, it.entry.frame_ms)); }
                    self.cos.viewer.show(ui, egui::Id::new("cos-viewer"), rect, t, anim_on, crate::skinmesh::CAM_DIST);
                }
                ui.add_space(2.0);
                if self.cos.tab == CosTab::Wings { self.wings_side(ui, left_w, &mut |a| acts.push(Act::Wing(a))); } else { match sel_item {
                    Some(it) => {
                        ui.label(RichText::new(&it.entry.name).font(body(22.0)).color(pal.text));
                        let e = &it.entry;
                        let info = if e.frames > 1 { format!("{} · {}×{} · {} Bilder · {} FPS", C::tier_label(e.width), e.width, e.height, e.frames, C::fps(e.frame_ms)) } else { format!("{} · {}×{}", C::tier_label(e.width), e.width, e.height) };
                        ui.label(RichText::new(info).font(body(17.0)).color(pal.muted));
                        ui.add_space(4.0);
                        if ui::pill_button_icon(ui, &pal, Icon::Brush, "CAPE BEARBEITEN", vec2(left_w - 56.0, 38.0), 11.0).clicked() { acts.push(Act::Edit); }
                    }
                    None => { ui.label(RichText::new("Kein Cape ausgewählt.").font(body(19.0)).color(pal.muted)); }
                } }
            });

            // ---- rechts: Bibliothek ----
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(body_h), |ui| {
                    // Kopfzeile: Vorschau an/aus + Kategorien (bei schmaler Breite untereinander)
                    let narrow = ui.available_width() < 640.0;
                    let lab = if self.cos.preview_on { "VORSCHAU: AN" } else { "VORSCHAU: AUS" };
                    let tabs = |ui: &mut egui::Ui, order: [(CosTab, &str); 4], acts: &mut Vec<Act>, cur: CosTab| {
                        for (t, label) in order {
                            let on = cur == t;
                            let (r, resp) = ui.allocate_exact_size(vec2(84.0, 36.0), Sense::click());
                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                            ui.painter().rect_filled(r, Rounding::same(7.0), if on { pal.sel } else if resp.hovered() { pal.pill_hover } else { pal.pill });
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, display_bold(10.0), if on { pal.text } else { pal.text2 });
                            if resp.clicked() { acts.push(Act::Tab(t)); }
                        }
                    };
                    let cur = self.cos.tab;
                    if narrow {
                        if ui::pill_button(ui, &pal, lab, vec2(170.0, 36.0), 11.0).on_hover_text("Vorschaubilder der Capes ein- oder ausschalten").clicked() { self.cos.preview_on = !self.cos.preview_on; }
                        ui.horizontal(|ui| { tabs(ui, [(CosTab::Cape, "CAPES"), (CosTab::Pet, "PETS"), (CosTab::Wings, "WINGS"), (CosTab::Head, "HEAD")], &mut acts, cur); });
                    } else {
                        ui.horizontal(|ui| {
                            if ui::pill_button(ui, &pal, lab, vec2(170.0, 36.0), 11.0).on_hover_text("Vorschaubilder der Capes ein- oder ausschalten").clicked() { self.cos.preview_on = !self.cos.preview_on; }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { tabs(ui, [(CosTab::Head, "HEAD"), (CosTab::Wings, "WINGS"), (CosTab::Pet, "PETS"), (CosTab::Cape, "CAPES")], &mut acts, cur); });
                        });
                    }
                    ui.add_space(8.0);
                    match self.cos.tab {
                        CosTab::Cape => self.cape_sections(ui, ctx, now, &mut |a| match a { CAct::Select(s) => acts.push(Act::Select(s)), CAct::Add => acts.push(Act::Add), CAct::Folder => acts.push(Act::Folder) }),
                        CosTab::Wings => self.wing_sections(ui, ctx, now, &mut |a| acts.push(Act::Wing(a))),
                        _ => { ui.label(RichText::new(if self.cos.tab == CosTab::Pet { "PETS" } else { "HEAD" }).font(display_bold(13.0)).color(pal.text2)); ui.add_space(6.0);
                            ui.label(RichText::new("Hier ist noch nichts drin.").font(body(19.0)).color(pal.muted)); }
                    }
                    ui.add_space(24.0);
                });
            });
        });

        for a in acts {
            match a {
                Act::Tab(t) => self.cos.tab = t,
                Act::Select(id) => match self.cape_lib.select(id.as_deref()) { Ok(()) => self.refresh_cosmetics(ctx), Err(e) => self.say(e.to_string(), true) },
                Act::Add => { if let Some((n, b, m)) = pick_cape_files() { self.cos_add_files(ctx, n, b, m); } }
                Act::Folder => open_path(&self.cape_lib.dir()),
                Act::Edit => self.open_cos_edit(ctx),
                Act::Wing(w) => self.wing_act(ctx, w),
            }
        }
        self.cos_edit_dialog(ctx);
        self.wing_dialog(ctx);
        // Hinweis beim Ziehen einer Datei über das Fenster
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && self.tab == Tab::Cosmetics {
            let r = ctx.screen_rect().shrink(14.0);
            egui::Area::new(egui::Id::new("cos-drop")).order(egui::Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
                ui.painter().rect_filled(r, Rounding::same(14.0), crate::theme::with_alpha(0, 0, 0, 150));
                ui.painter().text(r.center(), Align2::CENTER_CENTER, if self.cos.tab == CosTab::Wings { "WINGS-DATEIEN HIER ABLEGEN" } else { "CAPE HIER ABLEGEN" }, display_bold(20.0), Color32::WHITE);
            });
        }
    }

    fn cape_sections(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, now: f64, out: &mut dyn FnMut(CAct)) {
        let pal = self.pal.clone();
        let gap = 12.0;
        let cols = (((ui.available_width() - 14.0) + gap) / (170.0 + gap)).floor().max(2.0) as usize;
        let cw = ((ui.available_width() - 14.0) - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = cw * 1.45;
        let preview = self.cos.preview_on;
        // Nur die Karte unter dem Mauszeiger läuft (spart Leistung)
        let mut hover = self.cos.hover.take();
        let mut hovered_anim: Option<u32> = None;
        let lib = self.cape_lib.clone();

        // Karten bauen sich ihr Bild bei Bedarf selbst
        for i in 0..self.cos.items.len() {
            if self.cos.items[i].thumb.is_none() && !self.cos.items[i].tried {
                self.cos.items[i].tried = true;
                let e = self.cos.items[i].entry.clone();
                self.cos.items[i].thumb = self.cape_lib.read_png(&e).and_then(|p| cape_textures(ctx, &p, 1)).and_then(|mut t| t.pop());
            }
        }
        let selected = self.cos.selected.clone();

        let mut section = |ui: &mut egui::Ui, open: &mut bool, title: &str, own: bool, items: Vec<usize>, hint: Option<&str>, items_ref: &Vec<CapeItem>, out: &mut dyn FnMut(CAct)| {
            let narrow = ui.available_width() < 640.0;
            let head = |ui: &mut egui::Ui, open: &mut bool, _out: &mut dyn FnMut(CAct)| {
                let (r, resp) = ui.allocate_exact_size(vec2(240.0, 30.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                ui::icon(ui.painter(), if *open { Icon::Up } else { Icon::Down }, Rect::from_center_size(r.left_center() + vec2(8.0, 0.0), vec2(16.0, 16.0)), pal.muted);
                ui.painter().text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER, title, display_bold(13.0), pal.text2);
                if resp.clicked() { *open = !*open; }
            };
            if narrow {
                head(ui, open, out);
                if own { ui.horizontal(|ui| {
                    if ui::green_button(ui, &pal, "CAPE HOCHLADEN", vec2(190.0, 36.0), 12.0, true).clicked() { out(CAct::Add); }
                    if ui::pill_button(ui, &pal, "ORDNER", vec2(100.0, 36.0), 12.0).clicked() { out(CAct::Folder); }
                }); }
            } else {
                ui.horizontal(|ui| {
                    head(ui, open, out);
                    if own {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui::pill_button(ui, &pal, "ORDNER", vec2(110.0, 36.0), 12.0).clicked() { out(CAct::Folder); }
                            if ui::green_button(ui, &pal, "CAPE HOCHLADEN", vec2(200.0, 36.0), 12.0, true).clicked() { out(CAct::Add); }
                        });
                    }
                });
            }
            if !*open { ui.add_space(6.0); return; }
            if let Some(h) = hint { ui.add(egui::Label::new(RichText::new(h).font(body(17.0)).color(pal.muted)).wrap(true)); }
            ui.add_space(6.0);
            // Kacheln: bei „Eigene“ zuerst hochladen + „kein Cape“
            let mut tiles: Vec<Option<usize>> = vec![];
            if own { tiles.push(None); tiles.push(None); }
            tiles.extend(items.iter().map(|i| Some(*i)));
            for (row_i, row) in tiles.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (ci, t) in row.iter().enumerate() {
                        let pos = row_i * cols + ci;
                        let (rect, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        match t {
                            None if own && pos == 0 => {
                                ui.painter().rect_filled(rect, Rounding::same(12.0), if resp.hovered() { pal.ov(0.07) } else { pal.ov(0.03) });
                                dashed(ui.painter(), rect.shrink(1.0), Stroke::new(1.0_f32, pal.ov(0.25)));
                                ui::icon(ui.painter(), Icon::Plus, Rect::from_center_size(rect.center() - vec2(0.0, 36.0), vec2(34.0, 34.0)), pal.text);
                                ui.painter().text(rect.center() + vec2(0.0, -2.0), Align2::CENTER_CENTER, "CAPE HOCHLADEN", display_bold(10.0), pal.text);
                                let g = ui.painter().layout(String::from("PNG, GIF oder WebP (+ .mcmeta) wählen oder hierher ziehen"), body(17.0), pal.muted, rect.width() - 24.0);
                                ui.painter().galley(pos2(rect.center().x - g.size().x / 2.0, rect.center().y + 14.0), g, pal.muted);
                                if resp.clicked() { out(CAct::Add); }
                            }
                            None => {
                                let sel = selected.is_none();
                                ui.painter().rect(rect, Rounding::same(12.0), if sel { pal.sel } else if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(if sel { 1.8_f32 } else { 1.0_f32 }, if sel { pal.text } else { pal.line() }));
                                ui::icon(ui.painter(), Icon::Ban, Rect::from_center_size(rect.center() - vec2(0.0, 24.0), vec2(48.0, 48.0)), pal.muted);
                                ui.painter().text(pos2(rect.center().x, rect.bottom() - 46.0), Align2::CENTER_CENTER, "Kein Cape", body(22.0), pal.text);
                                ui.painter().text(pos2(rect.center().x, rect.bottom() - 24.0), Align2::CENTER_CENTER, "Ohne Cape spielen", body(17.0), pal.muted);
                                if sel { badge_check(ui, rect, &pal); }
                                if resp.clicked() { out(CAct::Select(None)); }
                            }
                            Some(i) => {
                                let it = &items_ref[*i];
                                let e = &it.entry;
                                let sel = selected.as_deref() == Some(&e.id);
                                ui.painter().rect(rect, Rounding::same(12.0), if sel { pal.sel } else if resp.hovered() { pal.ov(0.07) } else { pal.card() }, Stroke::new(if sel { 1.8_f32 } else { 1.0_f32 }, if sel { pal.text } else { pal.line() }));
                                let img = Rect::from_center_size(pos2(rect.center().x, rect.top() + 16.0 + (ch - 96.0) / 2.0), vec2((ch - 96.0) * 0.625, ch - 96.0));
                                if let Some(thumb) = &it.thumb {
                                    let mut shown = thumb;
                                    if preview && e.frames > 1 && resp.hovered() {
                                        if hover.as_ref().map(|h| h.id != e.id).unwrap_or(true) {
                                            hover = lib.read_png(e).and_then(|p| cape_textures(ctx, &p, e.frames)).map(|frames| HoverAnim { id: e.id.clone(), frames, since: None });
                                        }
                                        if let Some(h) = hover.as_mut() {
                                            // beim Überfahren immer mit dem ersten Bild anfangen
                                            let since = *h.since.get_or_insert(now);
                                            shown = &h.frames[frame_at(now - since, e.frames, e.frame_ms) % h.frames.len()];
                                            hovered_anim = Some(e.frame_ms);
                                            crate::ui::anim_repaint(ctx, until_next_frame(now - since, e.frame_ms));
                                        }
                                    }
                                    draw_cape(ui.painter(), img, shown);
                                    ui.painter().rect_stroke(img, 2.0, Stroke::new(1.0_f32, pal.line()));
                                }
                                if e.frames > 1 {
                                    let b = Rect::from_min_size(rect.min + vec2(10.0, 10.0), vec2(74.0, 18.0));
                                    ui.painter().rect_filled(b, Rounding::same(5.0), pal.green);
                                    ui.painter().text(b.center(), Align2::CENTER_CENTER, "ANIMIERT", display_bold(8.0), Color32::WHITE);
                                }
                                if sel { badge_check(ui, rect, &pal); }
                                let tp = ui.painter().with_clip_rect(rect);
                                tp.text(pos2(rect.center().x, rect.bottom() - 66.0), Align2::CENTER_CENTER, &e.name, body(21.0), pal.text);
                                tp.text(pos2(rect.center().x, rect.bottom() - 44.0), Align2::CENTER_CENTER, format!("{} · {}×{}", C::tier_label(e.width), e.width, e.height), body(17.0), pal.muted);
                                if e.frames > 1 { tp.text(pos2(rect.center().x, rect.bottom() - 24.0), Align2::CENTER_CENTER, format!("{} Bilder · {} FPS", e.frames, C::fps(e.frame_ms)), body(17.0), pal.muted); }
                                if resp.clicked() { out(CAct::Select(Some(e.id.clone()))); }
                            }
                        }
                    }
                });
                ui.add_space(gap - 8.0);
            }
            ui.add_space(10.0);
        };

        let idx = |pred: &dyn Fn(&CapeEntry) -> bool, items: &Vec<CapeItem>| -> Vec<usize> { items.iter().enumerate().filter(|(_, i)| pred(&i.entry)).map(|(n, _)| n).collect() };
        let items_snapshot: Vec<CapeItem> = std::mem::take(&mut self.cos.items);
        let own = idx(&|e| !e.official, &items_snapshot);
        let cc = idx(&|e| e.official && e.category.as_deref() != Some("creators"), &items_snapshot);
        let cr = idx(&|e| e.official && e.category.as_deref() == Some("creators"), &items_snapshot);
        let (mut o1, mut o2, mut o3) = (self.cos.open_own, self.cos.open_cc, self.cos.open_cr);
        section(ui, &mut o1, "EIGENE CAPES", true, own, Some("Breite = Vielfaches von 64 (ein Bild ist Breite × Breite/2). Animiert: GIF oder PNG-Streifen mit den Bildern untereinander, bis 60 Bilder. WebP-Capes mit .mcmeta werden automatisch umgerechnet. Auflösung, Bildzahl und Tempo werden erkannt."), &items_snapshot, out);
        if !cc.is_empty() { section(ui, &mut o2, "CRAFTERCLIENT", false, cc, None, &items_snapshot, out); }
        if !cr.is_empty() { section(ui, &mut o3, "CREATORS", false, cr, None, &items_snapshot, out); }
        self.cos.items = items_snapshot;
        self.cos.open_own = o1; self.cos.open_cc = o2; self.cos.open_cr = o3;
        if hovered_anim.is_none() { if let Some(h) = hover.as_mut() { h.since = None; } }
        self.cos.hover = hover;
        // die Figur links: nur im Takt ihrer Cape neu zeichnen
        if self.cos.view_tex.as_ref().map(|t| t.cape_animated()).unwrap_or(false) {
            if let Some((_, ms)) = self.selected_cape_anim() { crate::ui::anim_repaint(ctx, until_next_frame(now, ms)); }
        }
    }

    fn open_cos_edit(&mut self, ctx: &egui::Context) {
        let Some(it) = self.cos.selected.as_ref().and_then(|id| self.cos.items.iter().find(|i| &i.entry.id == id)) else { return };
        let e = &it.entry;
        let mut tags = vec![];
        if e.official { tags.push("Offiziell"); }
        let frames = self.cape_lib.read_png(e).and_then(|p| cape_textures(ctx, &p, e.frames));
        self.cos.edit = Some(CosEdit { id: e.id.clone(), name: e.name.clone(), frame_ms: e.frame_ms, meta: (e.width, e.height, e.frames), official: e.official, tags, png: None, frames, confirm_delete: false });
    }

    fn cos_edit_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.cos.edit.take() else { return };
        let pal = self.pal.clone();
        egui::Area::new(egui::Id::new("cos-dim")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.allocate_rect(r, Sense::click());
            ui.painter().rect_filled(r, 0.0, crate::theme::with_alpha(0, 0, 0, 150));
        });
        enum A { Save, Delete, Replace }
        let mut act: Option<A> = None;
        let mut keep = true;
        let now = crate::ui::anim_time(ctx);
        egui::Window::new("cos-edit").title_bar(false).resizable(false).collapsible(false).fixed_size([620.0, 430.0]).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::none().fill(pal.surface).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(26.0)))
            .show(ctx, |ui| {
            ui.label(RichText::new("CAPE BEARBEITEN").font(display_bold(13.0)).color(pal.text));
            ui.add_space(12.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let (panel, _) = ui.allocate_exact_size(vec2(200.0, 290.0), Sense::hover());
                ui.painter().rect_filled(panel, Rounding::same(14.0), Color32::from_black_alpha(55));
                if let Some(frames) = &d.frames {
                    let img = Rect::from_center_size(panel.center(), vec2(120.0, 192.0));
                    let f = frame_at(now, d.meta.2, d.frame_ms);
                    draw_cape(ui.painter(), img, &frames[f % frames.len()]);
                    ui.painter().rect_stroke(img, 2.0, Stroke::new(1.0_f32, pal.line()));
                    if d.meta.2 > 1 { crate::ui::anim_repaint(ctx, Duration::from_millis(16)); }
                }
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(RichText::new("NAME").font(display(10.0)).color(pal.muted));
                    ui.add_enabled(!d.official, egui::TextEdit::singleline(&mut d.name).desired_width(330.0).margin(vec2(10.0, 6.0)));
                    if d.meta.2 > 1 {
                        ui.label(RichText::new("ABSPIELTEMPO").font(display(10.0)).color(pal.muted));
                        ui.horizontal(|ui| {
                            if ui::pill_button(ui, &pal, "−", vec2(40.0, 34.0), 16.0).clicked() { d.frame_ms = C::step_frame_ms(d.frame_ms, -1); }
                            ui.add_sized([110.0, 34.0], egui::Label::new(RichText::new(format!("{} FPS", C::fps(d.frame_ms))).font(body(22.0)).color(pal.text)));
                            if ui::pill_button(ui, &pal, "+", vec2(40.0, 34.0), 16.0).clicked() { d.frame_ms = C::step_frame_ms(d.frame_ms, 1); }
                        });
                    }
                    ui.label(RichText::new("ERKANNT").font(display(10.0)).color(pal.muted));
                    ui.horizontal_wrapped(|ui| {
                        let mut chips = vec![C::tier_label(d.meta.0).to_string(), format!("{}×{}", d.meta.0, d.meta.1)];
                        if d.meta.2 > 1 { chips.push(format!("{} Bilder", d.meta.2)); }
                        chips.extend(d.tags.iter().map(|t| t.to_string()));
                        for c in chips {
                            let g = ui.painter().layout_no_wrap(c, body(18.0), pal.text);
                            let (r, _) = ui.allocate_exact_size(g.size() + vec2(18.0, 8.0), Sense::hover());
                            ui.painter().rect_filled(r, Rounding::same(10.0), pal.sel);
                            ui.painter().galley(r.center() - g.size() / 2.0, g, pal.text);
                        }
                    });
                    if !d.official {
                        ui.add_space(4.0);
                        if ui::pill_button_icon(ui, &pal, Icon::Upload, "DATEI ERSETZEN", vec2(220.0, 38.0), 11.0).clicked() { act = Some(A::Replace); }
                        let label = if d.confirm_delete { "WIRKLICH LÖSCHEN?" } else { "CAPE LÖSCHEN" };
                        if ui::button_icon(ui, pal.red, pal.red.gamma_multiply(1.25), Icon::Trash, label, vec2(220.0, 38.0), 11.0).clicked() {
                            if d.confirm_delete { act = Some(A::Delete); } else { d.confirm_delete = true; }
                        }
                    } else {
                        ui.add(egui::Label::new(RichText::new("Offizielle Capes kann man nicht ändern oder löschen, nur das Tempo.").font(body(17.0)).color(pal.muted)).wrap(true));
                    }
                });
            });
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::green_button(ui, &pal, "SPEICHERN", vec2(170.0, 40.0), 12.0, true).clicked() { act = Some(A::Save); }
                if ui::pill_button(ui, &pal, "ABBRECHEN", vec2(150.0, 40.0), 12.0).clicked() { keep = false; }
            });
        });
        match act {
            Some(A::Replace) => {
                if let Some((_, b, m)) = pick_cape_files() {
                    match C::convert_upload(&b, m.as_deref()) {
                        Ok(c) => match C::check_strip(&c.png) {
                            Ok(meta) => {
                                d.meta = (meta.width, meta.height, meta.frames);
                                d.frame_ms = c.frame_ms.unwrap_or_else(|| C::auto_frame_ms(meta.frames));
                                d.tags = if c.from_gif { vec!["aus GIF"] } else if c.converted { vec!["umgerechnet (WebP/.mcmeta)"] } else { vec![] };
                                d.frames = cape_textures(ctx, &c.png, meta.frames);
                                d.png = Some(c.png);
                            }
                            Err(e) => self.say(e.to_string(), true),
                        },
                        Err(e) => self.say(e.to_string(), true),
                    }
                }
            }
            Some(A::Save) => {
                let name = if d.official { None } else { Some(d.name.as_str()) };
                match self.cape_lib.update(&d.id, name, d.png.as_deref(), Some(d.frame_ms)) { Ok(()) => { self.refresh_cosmetics(ctx); keep = false; } Err(e) => self.say(e.to_string(), true) }
            }
            Some(A::Delete) => match self.cape_lib.remove(&d.id) { Ok(()) => { self.refresh_cosmetics(ctx); keep = false; } Err(e) => self.say(e.to_string(), true) },
            None => {}
        }
        if keep { self.cos.edit = Some(d); }
    }
}

enum CAct { Select(Option<String>), Add, Folder }

pub(super) fn badge_check(ui: &mut egui::Ui, rect: Rect, _pal: &Palette) {
    let c = pos2(rect.right() - 22.0, rect.top() + 22.0);
    ui.painter().circle_filled(c, 13.0, Color32::WHITE);
    ui::icon(ui.painter(), Icon::Check, Rect::from_center_size(c, vec2(16.0, 16.0)), Color32::from_rgb(20, 24, 32));
}

pub(super) fn dashed(p: &egui::Painter, r: Rect, stroke: Stroke) {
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
