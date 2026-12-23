//! Instanz-Detailansicht (Port aus dem Electron-Launcher): Inhalt (Mods, Resource Packs, Shader), Welten und Logs.
//! Untermodul von `app`, damit es auf den App-Zustand zugreifen kann.
use super::*;
use crate::content::{self, Item, Kind, World};

#[derive(Clone, Copy, PartialEq)]
pub enum DTab { Content, Worlds, Logs }

pub struct Detail {
    pub id: String,
    pub tab: DTab,
    pub query: String,
    /// 0 = alle, 1 = aktiv, 2 = aus
    pub filter: u8,
    pub kind: Option<Kind>,
    pub items: Vec<Item>,
    pub worlds: Option<Vec<World>>,
    pub wq: String,
    pub logs: String,
}

enum DAct {
    Back,
    Tab(DTab),
    Refresh,
    UpdateAll,
    Play,
    PlayWorld(String),
    Rename,
    PickGroup,
    DeleteInstance,
    Folder(&'static str),
    Browse,
    OpenProject(Box<crate::modhub::Hit>, crate::modhub::PType),
    Upload,
    SwitchVersion(String, crate::modhub::PType, String, Option<String>),
    Toggle(Kind, String),
    AskDeleteContent(Kind, String, String),
    OpenWorldFolder(String),
    AskDeleteWorld(String, String),
}

/// „vor 1 Stunde“, „gestern“, „vor 5 Tagen“ … (wie relTime im Original, deutsche Schreibweise)
fn rel_time(ts_ms: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    rel_time_at(ts_ms, now)
}

fn rel_time_at(ts_ms: u64, now_ms: u64) -> String {
    if ts_ms == 0 { return String::new(); }
    let s = now_ms.saturating_sub(ts_ms) / 1000;
    // (Sekunden je Einheit, bei genau 1, Mehrzahl-Endung)
    const UNITS: [(u64, &str, &str); 6] = [
        (31_536_000, "letztes Jahr", "Jahren"), (2_592_000, "vor 1 Monat", "Monaten"), (604_800, "vor 1 Woche", "Wochen"),
        (86_400, "gestern", "Tagen"), (3_600, "vor 1 Stunde", "Stunden"), (60, "vor 1 Minute", "Minuten"),
    ];
    for (size, one, many) in UNITS {
        if s < size { continue; }
        let n = s / size;
        return match (size, n) {
            (_, 1) => one.to_string(),
            (86_400, 2) => "vorgestern".to_string(),
            _ => format!("vor {n} {many}"),
        };
    }
    "gerade eben".to_string()
}

pub(super) fn mode_label(w: &World) -> &'static str {
    if w.hardcore { return "Hardcore"; }
    match w.mode.as_str() {
        "survival" => "Überlebensmodus",
        "creative" => "Kreativmodus",
        "adventure" => "Abenteuermodus",
        "spectator" => "Zuschauermodus",
        _ => "",
    }
}

pub fn chip(ui: &mut egui::Ui, pal: &Palette, text: &str, active: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), display_bold(11.0), if active { pal.green } else { pal.text2 });
    let gs = g.size();
    let (rect, resp) = ui.allocate_exact_size(gs + vec2(26.0, 14.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if active { crate::theme::with_alpha(pal.green.r(), pal.green.g(), pal.green.b(), 40) } else if resp.hovered() { pal.pill_hover } else { pal.pill };
    ui.painter().rect(rect, Rounding::same(14.0), fill, Stroke::new(1.0_f32, if active { pal.green } else { pal.line() }));
    ui.painter().galley(rect.center() - gs / 2.0, g, pal.text);
    resp
}

/// Umschalter-Knopf (Tabs wie INHALT / WELTEN / LOGS).
pub fn seg_button(ui: &mut egui::Ui, pal: &Palette, text: &str, active: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), display_bold(12.0), if active { pal.green } else { pal.muted });
    let gs = g.size();
    let (rect, resp) = ui.allocate_exact_size(vec2(gs.x + 34.0, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if active { ui.painter().rect_filled(rect, Rounding::same(10.0), crate::theme::with_alpha(pal.green.r(), pal.green.g(), pal.green.b(), 40)); }
    else if resp.hovered() { ui.painter().rect_filled(rect, Rounding::same(10.0), pal.ov(0.06)); }
    ui.painter().galley(rect.center() - gs / 2.0, g, pal.text);
    resp
}

pub fn search_box(ui: &mut egui::Ui, pal: &Palette, text: &mut String, hint: &str, w: f32) {
    let r = ui.add_sized([w.max(120.0), 40.0], egui::TextEdit::singleline(text).hint_text(RichText::new(hint).color(pal.muted)).margin(vec2(36.0, 8.0)));
    ui::icon(ui.painter(), Icon::Search, Rect::from_center_size(pos2(r.rect.left() + 18.0, r.rect.center().y), vec2(18.0, 18.0)), pal.muted);
}

pub fn trunc(ui: &mut egui::Ui, text: RichText) {
    ui.add(egui::Label::new(text).truncate(true));
}

fn menu_item(ui: &mut egui::Ui, pal: &Palette, text: &str, danger: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(230.0, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() { ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), Rounding::same(8.0), pal.ov(0.07)); }
    ui.painter().text(pos2(rect.left() + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, text, display(12.0), if danger { pal.err_text } else { pal.text });
    resp
}

impl App {
    pub(super) fn open_detail(&mut self, ctx: &egui::Context, id: &str) {
        self.detail = Some(Detail {
            id: id.to_string(), tab: DTab::Content, query: String::new(), filter: 0, kind: None,
            items: vec![], worlds: None, wq: String::new(), logs: String::new(),
        });
        self.detail_reload_content(ctx, id);
    }

    /// Dateiliste sofort lesen (schnell), Details und Icons kommen danach im Hintergrund.
    pub(super) fn detail_reload_content(&mut self, ctx: &egui::Context, id: &str) {
        let Ok(dir) = self.store.dir(id) else { return };
        let mut items = content::list_content_quick(&dir);
        self.apply_mod_cache(ctx, id, &dir, &mut items);
        if let Some(d) = self.detail.as_mut() {
            if d.id == id { d.items = items; }
        }
        self.spawn_enrich(ctx, id.to_string(), dir);
    }

    pub(super) fn on_detail_local(&mut self, inst: String, infos: Vec<(String, String, String, Vec<String>, Option<String>)>) {
        let Some(d) = self.detail.as_mut() else { return };
        if d.id != inst { return; }
        for (key, name, version, authors, icon) in infos {
            if let Some(it) = d.items.iter_mut().find(|i| i.key() == key) {
                it.name = name; it.version = version; it.authors = authors;
                if it.icon.is_none() { it.icon = icon; }
            }
        }
        d.items.sort_by_key(|i| i.name.to_lowercase());
    }

    pub(super) fn on_detail_meta(&mut self, inst: String, metas: Vec<(String, crate::modhub::Meta)>) {
        let Some(d) = self.detail.as_mut() else { return };
        if d.id != inst { return; }
        for (key, m) in metas {
            if let Some(it) = d.items.iter_mut().find(|i| i.key() == key) {
                it.project_id = Some(m.project_id);
                if !m.title.is_empty() { it.name = m.title; }
                if m.icon.is_some() { it.icon = m.icon; }
                it.owner = m.owner;
                it.owner_avatar = m.owner_avatar;
            }
        }
        d.items.sort_by_key(|i| i.name.to_lowercase());
    }

    pub(super) fn detail_delete_content(&mut self, kind: Kind, file: &str) {
        let Some(id) = self.detail.as_ref().map(|d| d.id.clone()) else { return };
        let r = self.store.dir(&id).and_then(|dir| content::delete_content(&dir, kind, file));
        match r {
            Ok(()) => { if let Some(d) = self.detail.as_mut() { d.items.retain(|i| !(i.kind == kind && i.file == file)); } }
            Err(e) => self.say(e.to_string(), true),
        }
    }

    pub(super) fn detail_delete_world(&mut self, folder: &str) {
        let Some(id) = self.detail.as_ref().map(|d| d.id.clone()) else { return };
        let r = self.store.dir(&id).and_then(|dir| content::delete_world(&dir.join("saves"), folder));
        match r {
            Ok(()) => { if let Some(w) = self.detail.as_mut().and_then(|d| d.worlds.as_mut()) { w.retain(|x| x.folder != folder); } }
            Err(e) => self.say(e.to_string(), true),
        }
    }

    pub(super) fn page_detail(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let inst = self.detail.as_ref().and_then(|d| self.store.get(&d.id)).cloned();
        let Some(inst) = inst else { self.detail = None; return };
        let Some(mut d) = self.detail.take() else { return };

        let running = self.running.contains(&inst.id);
        let busy = self.busy(&inst.id);
        let mut acts: Vec<DAct> = vec![];

        ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            ui.add_space(22.0);
            if super::hub_ui::back_link(ui, &pal, "INSTANZEN").clicked() { acts.push(DAct::Back); }
            ui.add_space(14.0);

            // ----- Kopf: Icon, Name, Spielen, Menü -----
            ui.horizontal(|ui| {
                let (ib, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                ui.painter().rect(ib, Rounding::same(12.0), pal.ov(0.05), Stroke::new(1.0_f32, pal.line()));
                self.draw_inst_icon(ui.painter(), ib.shrink(if inst.crafter_client { 9.0 } else { 14.0 }), inst.crafter_client);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&inst.name).font(body(36.0)).color(pal.text));
                    let info = if running { "Läuft".to_string() } else { format!("Spielzeit: {}", fmt_playtime(inst.playtime_ms)) };
                    ui.label(RichText::new(format!("Fabric {}    •    {}", inst.mc_version, info)).font(body(18.0)).color(pal.muted));
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (gr, gear) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
                    let gear = gear.on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect(gr, Rounding::same(12.0), if gear.hovered() { pal.pill_hover } else { pal.ov(0.04) }, Stroke::new(1.0_f32, pal.line()));
                    ui::icon(ui.painter(), Icon::Sliders, gr.shrink(14.0), pal.text);
                    let pid = ui.make_persistent_id("detail-menu");
                    if gear.clicked() { ui.memory_mut(|m| m.toggle_popup(pid)); }
                    egui::popup_below_widget(ui, pid, &gear, |ui| {
                        ui.set_min_width(230.0);
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        let close = |ui: &mut egui::Ui| ui.memory_mut(|m| m.close_popup());
                        if menu_item(ui, &pal, "GRUPPE ÄNDERN", false).clicked() { acts.push(DAct::PickGroup); close(ui); }
                        if menu_item(ui, &pal, "UMBENENNEN", false).clicked() { acts.push(DAct::Rename); close(ui); }
                        if menu_item(ui, &pal, "ORDNER ÖFFNEN", false).clicked() { acts.push(DAct::Folder("")); close(ui); }
                        if !inst.builtin && menu_item(ui, &pal, "INSTANZ LÖSCHEN", true).clicked() { acts.push(DAct::DeleteInstance); close(ui); }
                    });
                    ui.add_space(6.0);
                    let en = !(running || busy);
                    let label = if running { "LÄUFT" } else { "SPIELEN" };
                    let clicked = if en { ui::button_icon(ui, pal.green, pal.green_hover, Icon::Play, label, vec2(160.0, 48.0), 14.0).clicked() }
                        else { ui::green_button(ui, &pal, label, vec2(160.0, 48.0), 14.0, false).clicked() };
                    if clicked { acts.push(DAct::Play); }
                });
            });
            ui.add_space(16.0);
            let line_y = ui.cursor().top();
            ui.painter().line_segment([pos2(ui.min_rect().left(), line_y), pos2(ui.max_rect().right(), line_y)], Stroke::new(1.0_f32, pal.line()));
            ui.add_space(16.0);

            // ----- Tabs -----
            egui::Frame::none().fill(pal.ov(0.04)).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(14.0)).inner_margin(egui::Margin::same(4.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (t, label) in [(DTab::Content, "INHALT"), (DTab::Worlds, "WELTEN"), (DTab::Logs, "LOGS")] {
                        if seg_button(ui, &pal, label, d.tab == t).clicked() && d.tab != t { acts.push(DAct::Tab(t)); }
                    }
                });
            });
            ui.add_space(16.0);

            match d.tab {
                DTab::Content => self.tab_content(ui, ctx, &pal, &inst, &mut d, &mut acts),
                DTab::Worlds => self.tab_worlds(ui, ctx, &pal, &mut d, &mut acts, running || busy),
                DTab::Logs => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Ausgabe des letzten Starts").font(body(18.0)).color(pal.muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui::pill_button(ui, &pal, "AKTUALISIEREN", vec2(170.0, 34.0), 12.0).clicked() { acts.push(DAct::Refresh); }
                        });
                    });
                    ui.add_space(6.0);
                    let mut shown: &str = if d.logs.is_empty() { "Noch kein Log vorhanden. Starte die Instanz einmal." } else { d.logs.as_str() };
                    ui.spacing_mut().scroll.floating_allocated_width = 0.0;
                    egui::ScrollArea::vertical().id_source("logscroll").max_height(520.0).stick_to_bottom(true).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut shown).font(FontId::monospace(14.0)).desired_width(f32::INFINITY).desired_rows(22));
                    });
                }
            }
            ui.add_space(30.0);
        });

        // ----- Aktionen ausführen -----
        let id = inst.id.clone();
        let mut close = false;
        let had_acts = !acts.is_empty();
        for a in acts {
            let r: anyhow::Result<()> = (|| {
                match a {
                    DAct::Back => close = true,
                    DAct::Tab(t) => {
                        d.tab = t;
                        let dir = self.store.dir(&id)?;
                        match t {
                            DTab::Content => {}
                            DTab::Worlds => { if d.worlds.is_none() { d.worlds = Some(content::list_worlds(&dir.join("saves"))); } }
                            DTab::Logs => d.logs = content::read_log(&dir),
                        }
                    }
                    DAct::Refresh => {
                        let dir = self.store.dir(&id)?;
                        match d.tab {
                            DTab::Content => {
                                // wie beim Öffnen: gespeicherte Namen, Versionen und Icons sofort einsetzen
                                let mut items = content::list_content_quick(&dir);
                                self.apply_mod_cache(ctx, &id, &dir, &mut items);
                                d.items = items;
                                self.spawn_enrich(ctx, id.clone(), dir);
                            }
                            DTab::Worlds => d.worlds = Some(content::list_worlds(&dir.join("saves"))),
                            DTab::Logs => d.logs = content::read_log(&dir),
                        }
                    }
                    DAct::UpdateAll => self.start_mod_update(ctx, &id)?,
                    DAct::Play => self.start(ctx, &id),
                    DAct::PlayWorld(folder) => { self.quick_world = Some(folder); self.start(ctx, &id); }
                    DAct::Rename => self.dialog = Some(Dialog::Rename(id.clone(), inst.name.clone())),
                    DAct::PickGroup => self.dialog = Some(Dialog::PickGroup(id.clone())),
                    DAct::DeleteInstance => self.dialog = Some(Dialog::DeleteInstance(id.clone())),
                    DAct::Folder(sub) => { let dir = self.store.dir(&id)?; open_path(&dir.join(sub)); }
                    DAct::Browse => self.open_browse(ctx, &id),
                    DAct::OpenProject(hit, ty) => self.open_project_direct(ctx, &id, *hit, ty),
                    DAct::SwitchVersion(pid, ty, title, icon) => self.open_switch(ctx, &id, &pid, ty, title, icon),
                    DAct::Upload => {
                        let files = rfd::FileDialog::new().set_title("Mods, Resource Packs oder Shader auswählen")
                            .add_filter("Mods, Resource Packs, Shader", &["jar", "zip"]).pick_files();
                        if let Some(files) = files {
                            let dir = self.store.dir(&id)?;
                            let n = content::add_content(&dir, &files)?;
                            let mut items = content::list_content_quick(&dir);
                            self.apply_mod_cache(ctx, &id, &dir, &mut items);
                            d.items = items;
                            self.spawn_enrich(ctx, id.clone(), dir);
                            self.say(if n == 1 { "1 Datei hinzugefügt.".to_string() } else { format!("{n} Dateien hinzugefügt.") }, false);
                        }
                    }
                    DAct::Toggle(kind, file) => {
                        let dir = self.store.dir(&id)?;
                        let next = content::toggle_content(&dir, kind, &file)?;
                        if let Some(it) = d.items.iter_mut().find(|i| i.kind == kind && i.file == file) {
                            it.enabled = !it.enabled;
                            it.file = next;
                        }
                    }
                    DAct::AskDeleteContent(kind, file, name) => self.dialog = Some(Dialog::DeleteContent(kind, file, name)),
                    DAct::OpenWorldFolder(folder) => {
                        let dir = self.store.dir(&id)?;
                        open_path(&content::world_path(&dir.join("saves"), &folder)?);
                    }
                    DAct::AskDeleteWorld(folder, name) => self.dialog = Some(Dialog::DeleteWorld(folder, name)),
                }
                Ok(())
            })();
            if let Err(e) = r { self.say(e.to_string(), true); }
        }
        if !close && self.detail.is_none() { self.detail = Some(d); }
        // Ohne das zeichnet egui den neuen Zustand erst bei der nächsten Mausbewegung -> wirkt verzögert.
        if had_acts { ctx.request_repaint(); }
    }

    fn tab_content(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, inst: &Instance, d: &mut Detail, acts: &mut Vec<DAct>) {
        // Vom Launcher verwaltet
        ui::card(pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ib, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                ui.painter().rect(ib, Rounding::same(10.0), pal.ov(0.05), Stroke::new(1.0_f32, pal.line()));
                self.draw_inst_icon(ui.painter(), ib.shrink(if inst.crafter_client { 7.0 } else { 10.0 }), inst.crafter_client);
                ui.vertical(|ui| {
                    ui.label(RichText::new(if inst.crafter_client { "CrafterClient" } else { "Fabric" }).font(body(24.0)).color(pal.text));
                    ui.label(RichText::new(if inst.crafter_client { "Client-Mod, wird vom Launcher geladen" } else { "Nur Fabric, ohne CrafterClient" }).font(body(17.0)).color(pal.muted));
                });
            });
            ui.add_space(6.0);
            let y = ui.cursor().top();
            ui.painter().line_segment([pos2(ui.min_rect().left() - 8.0, y), pos2(ui.max_rect().right() + 8.0, y)], Stroke::new(1.0_f32, pal.line()));
            ui.add_space(8.0);
            ui.label(RichText::new("Vom Launcher verwaltet. Die Fabric API wird automatisch aktuell gehalten.").font(body(16.0)).color(pal.muted));
        });
        ui.add_space(18.0);
        ui.label(RichText::new("Zusätzliche Inhalte").font(body(26.0)).color(pal.text));
        ui.add_space(8.0);

        // Werkzeugleiste
        ui.horizontal(|ui| {
            let w = ui.available_width() - 2.0 * 10.0 - 200.0 - 250.0;
            let hint = format!("{} Projekte durchsuchen …", d.items.len());
            search_box(ui, pal, &mut d.query, &hint, w);
            if ui::button_icon(ui, pal.green, pal.green_hover, Icon::Down, "MODS SUCHEN", vec2(200.0, 40.0), 12.0).clicked() { acts.push(DAct::Browse); }
            if ui::button_icon(ui, pal.pill, pal.pill_hover, Icon::Upload, "DATEIEN HOCHLADEN", vec2(250.0, 40.0), 12.0).clicked() { acts.push(DAct::Upload); }
        });
        ui.add_space(8.0);

        // Filter
        // Es ist immer genau ein Chip aktiv: ALLE / AKTIV / AUS (über alle Arten) ODER eine Art (Mods, Resource Packs, Shader).
        let n_on = d.items.iter().filter(|m| m.enabled).count();
        let counts = [d.items.len(), n_on, d.items.len() - n_on];
        let kind_counts: Vec<usize> = Kind::ALL.iter().map(|k| d.items.iter().filter(|m| m.kind == *k).count()).collect();
        let (mut new_filter, mut new_kind, mut refresh, mut update_all) = (d.filter, d.kind, false, false);
        ui.horizontal(|ui| {
            for (i, label) in ["ALLE", "AKTIV", "AUS"].iter().enumerate() {
                if chip(ui, pal, &format!("{} {}", label, counts[i]), d.kind.is_none() && d.filter == i as u8).clicked() { new_filter = i as u8; new_kind = None; }
            }
            ui.add_space(8.0);
            for (i, k) in Kind::ALL.iter().enumerate() {
                let label = match k { Kind::Mod => "MODS", Kind::ResourcePack => "RESOURCE PACKS", Kind::Shader => "SHADER" };
                if chip(ui, pal, &format!("{label} {}", kind_counts[i]), d.kind == Some(*k)).clicked() { new_kind = if d.kind == Some(*k) { None } else { Some(*k) }; new_filter = 0; }
            }
            let updating = self.mod_update.is_some();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Klick-Rückmeldung: Das Symbol dreht sich einmal, Symbol und Text sind dabei etwas dunkler.
                const SPIN_SECS: f64 = 0.8;
                let spin_id = egui::Id::new("content-refresh-spin");
                let now = crate::ui::anim_time(ctx);
                let started: Option<f64> = ctx.data(|d| d.get_temp(spin_id));
                let t = started.map_or(1.0, |s| ((now - s) / SPIN_SECS).clamp(0.0, 1.0)) as f32;
                let spinning = t < 1.0;
                let col = if spinning { pal.green.gamma_multiply(0.55) } else { pal.green };
                let g = ui.painter().layout_no_wrap("AKTUALISIEREN".to_string(), display(12.0), col);
                let (r, resp) = ui.allocate_exact_size(g.size() + vec2(30.0, 10.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let angle = std::f32::consts::TAU * (1.0 - (1.0 - t).powi(3)); // schnell los, sanft aus
                ui::icon_rotate_angle(ui.painter(), Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(13.0, 13.0)), col, angle);
                ui.painter().galley(pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, col);
                if spinning { crate::ui::anim_repaint(ctx, std::time::Duration::ZERO); }
                if resp.clicked() {
                    ctx.data_mut(|d| d.insert_temp(spin_id, now));
                    ctx.request_repaint();
                    refresh = true;
                }
                // Alle Mods auf die neueste Version bringen (links neben AKTUALISIEREN)
                ui.add_space(8.0);
                // gleicher Stil wie AKTUALISIEREN: flach, grün, Symbol + Text
                let label = if updating { "PRÜFE …" } else { "UPDATE ALL" };
                let ucol = if updating { pal.green.gamma_multiply(0.55) } else { pal.green };
                let ug = ui.painter().layout_no_wrap(label.to_string(), display(12.0), ucol);
                let (ur, uresp) = ui.allocate_exact_size(ug.size() + vec2(30.0, 10.0), Sense::click());
                let uresp = uresp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Alle Mods auf die neueste Version bringen");
                ui::icon(ui.painter(), Icon::Up, Rect::from_center_size(pos2(ur.left() + 8.0, ur.center().y), vec2(13.0, 13.0)), ucol);
                ui.painter().galley(pos2(ur.left() + 22.0, ur.center().y - ug.size().y / 2.0), ug, ucol);
                if uresp.clicked() && !updating {
                    update_all = true;
                }
            });
        });
        if refresh { acts.push(DAct::Refresh); }
        if update_all { acts.push(DAct::UpdateAll); }
        // Auswahl dauerhaft merken (sonst gilt sie nur für den Frame des Klicks)
        if d.filter != new_filter || d.kind != new_kind {
            d.filter = new_filter;
            d.kind = new_kind;
            ctx.request_repaint();
        }
        let filter = new_filter;
        let kind = new_kind;
        ui.add_space(12.0);

        let q = d.query.trim().to_lowercase();
        let shown: Vec<&Item> = d.items.iter().filter(|m| {
            kind.map_or(true, |k| m.kind == k)
                && (filter == 0 || (filter == 1) == m.enabled)
                && (q.is_empty() || format!("{} {} {}", m.name, m.file, m.authors.join(" ")).to_lowercase().contains(&q))
        }).collect();

        if shown.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(if d.items.is_empty() { "Noch keine zusätzlichen Inhalte." } else { "Keine Treffer." }).font(body(22.0)).color(pal.text2));
            if d.items.is_empty() {
                ui.label(RichText::new("Über „Mods suchen“ findest du Mods auf Modrinth, eigene Dateien fügst du mit „Dateien hochladen“ hinzu.").font(body(17.0)).color(pal.muted));
            }
        } else {
            egui::Frame::none().fill(pal.card()).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(12.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                // Kopfzeile
                let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                let hp = ui.painter();
                hp.text(pos2(hr.left() + 20.0, hr.center().y), egui::Align2::LEFT_CENTER, "PROJEKT", display(11.0), pal.muted);
                hp.text(pos2(hr.left() + hr.width() * 0.5, hr.center().y), egui::Align2::LEFT_CENTER, "VERSION / ART", display(11.0), pal.muted);
                hp.text(pos2(hr.right() - 20.0, hr.center().y), egui::Align2::RIGHT_CENTER, "AKTIONEN", display(11.0), pal.muted);
                hp.line_segment([hr.left_bottom(), hr.right_bottom()], Stroke::new(1.0_f32, pal.line()));
                for (i, it) in shown.iter().enumerate() {
                    self.content_row(ui, ctx, pal, it, i + 1 < shown.len(), acts);
                }
            });
        }
    }

    fn content_row(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, it: &Item, line: bool, acts: &mut Vec<DAct>) {
        let dim = if it.enabled { 1.0 } else { 0.5 };
        let col = |c: Color32| c.gamma_multiply(dim);
        let linked = it.project_id.is_some();
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 88.0), if linked { Sense::click() } else { Sense::hover() });
        let row = if linked { row.on_hover_cursor(CursorIcon::PointingHand) } else { row };
        if row.clicked() {
            if let Some(pid) = &it.project_id {
                let ty = match it.kind { Kind::Mod => crate::modhub::PType::Mod, Kind::ResourcePack => crate::modhub::PType::ResourcePack, Kind::Shader => crate::modhub::PType::Shader };
                let hit = crate::modhub::Hit {
                    id: pid.clone(), slug: pid.clone(), title: it.name.clone(),
                    author: it.owner.clone().unwrap_or_else(|| it.authors.join(", ")),
                    description: String::new(), downloads: 0, follows: 0, icon: it.icon.clone(),
                    categories: vec![], client_side: String::new(), server_side: String::new(), updated: 0,
                };
                acts.push(DAct::OpenProject(Box::new(hit), ty));
            }
        }
        if ui.rect_contains_pointer(rect) { ui.painter().rect_filled(rect.shrink(1.0), Rounding::same(10.0), pal.ov(0.03)); }
        if line { ui.painter().line_segment([rect.left_bottom() + vec2(0.0, 0.0), rect.right_bottom()], Stroke::new(1.0_f32, pal.line())); }

        // Icon
        let ir = Rect::from_min_size(pos2(rect.left() + 18.0, rect.center().y - 31.0), vec2(62.0, 62.0));
        self.paint_thumb(ui, ctx, ir, it.icon.as_deref(), 10.0);
        if !it.enabled { ui.painter().rect_filled(ir, Rounding::same(10.0), Color32::from_black_alpha(110)); }

        // Name + Autor
        let name_x = ir.right() + 14.0;
        let name_w = (rect.left() + rect.width() * 0.5 - 20.0 - name_x).max(60.0);
        let clip = Rect::from_min_size(pos2(name_x, rect.top()), vec2(name_w, rect.height()));
        let p = ui.painter().with_clip_rect(clip);
        p.text(pos2(name_x, rect.center().y - 12.0), egui::Align2::LEFT_CENTER, &it.name, body(21.0), col(pal.text));
        let author_y = rect.center().y + 14.0;
        let mut ax = name_x;
        if let Some(owner) = &it.owner {
            let ar = Rect::from_center_size(pos2(ax + 10.0, author_y), vec2(20.0, 20.0));
            self.paint_avatar(ui, ctx, ar, it.owner_avatar.as_deref());
            ax += 28.0;
            p.text(pos2(ax, author_y), egui::Align2::LEFT_CENTER, owner, body(17.0), col(pal.text2));
        } else if !it.authors.is_empty() {
            p.text(pos2(ax, author_y), egui::Align2::LEFT_CENTER, it.authors.join(", "), body(17.0), col(pal.muted));
        }

        // Version / Art
        let vx = rect.left() + rect.width() * 0.5;
        let vclip = Rect::from_min_max(pos2(vx, rect.top()), pos2(rect.right() - 210.0, rect.bottom()));
        let vp = ui.painter().with_clip_rect(vclip);
        let v1 = if it.kind == Kind::Mod { if it.version.is_empty() { "–".to_string() } else { it.version.clone() } } else { it.kind.label().to_string() };
        vp.text(pos2(vx, rect.center().y - 11.0), egui::Align2::LEFT_CENTER, v1, body(22.0), col(pal.text));
        vp.text(pos2(vx, rect.center().y + 14.0), egui::Align2::LEFT_CENTER, &it.file, body(16.0), col(pal.muted));

        // Aktionen: Schalter + Löschen
        let tr = Rect::from_center_size(pos2(rect.right() - 36.0, rect.center().y), vec2(34.0, 34.0));
        let tresp = ui.interact(tr, ui.id().with(("del", it.kind.dir(), &it.file)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Entfernen");
        if tresp.hovered() { ui.painter().rect_filled(tr, Rounding::same(8.0), pal.ov(0.08)); }
        ui::icon(ui.painter(), Icon::Trash, tr.shrink(8.0), pal.text2);
        if tresp.clicked() { acts.push(DAct::AskDeleteContent(it.kind, it.file.clone(), it.name.clone())); }

        let sw = Rect::from_min_size(pos2(tr.left() - 14.0 - 46.0, rect.center().y - 13.0), vec2(46.0, 26.0));
        // Version wechseln: links neben dem Ein/Aus-Schalter (nur bei Projekten, die Modrinth kennt)
        if let Some(pid) = &it.project_id {
            let b = Rect::from_center_size(pos2(sw.left() - 26.0, rect.center().y), vec2(34.0, 34.0));
            let resp = ui.interact(b, ui.id().with(("swap", it.kind.dir(), &it.file)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Version wechseln");
            if resp.hovered() { ui.painter().rect_filled(b, Rounding::same(8.0), pal.ov(0.08)); }
            ui::icon(ui.painter(), Icon::Swap, b.shrink(7.0), pal.text2);
            if resp.clicked() {
                let ty = match it.kind { Kind::Mod => crate::modhub::PType::Mod, Kind::ResourcePack => crate::modhub::PType::ResourcePack, Kind::Shader => crate::modhub::PType::Shader };
                acts.push(DAct::SwitchVersion(pid.clone(), ty, it.name.clone(), it.icon.clone()));
            }
        }
        let mut on = it.enabled;
        // eigenes Kind-Ui: allocate_ui_at_rect würde den Cursor zurücksetzen und die Zeilen übereinanderlegen
        let mut sw_ui = ui.child_ui(sw, Layout::left_to_right(Align::Center));
        let r = ui::toggle(&mut sw_ui, pal, &mut on);
        if r.changed() { acts.push(DAct::Toggle(it.kind, it.file.clone())); }
    }

    fn tab_worlds(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, d: &mut Detail, acts: &mut Vec<DAct>, play_disabled: bool) {
        // Beim ersten Öffnen laden
        if d.worlds.is_none() {
            if let Ok(dir) = self.store.dir(&d.id) { d.worlds = Some(content::list_worlds(&dir.join("saves"))); }
        }
        let worlds: Vec<World> = d.worlds.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            let w = ui.available_width() - 10.0 - 190.0;
            let hint = format!("{} Welten durchsuchen …", worlds.len());
            search_box(ui, pal, &mut d.wq, &hint, w);
            if ui::pill_button_icon(ui, pal, Icon::Refresh, "AKTUALISIEREN", vec2(190.0, 40.0), 12.0).clicked() { acts.push(DAct::Refresh); }
        });
        ui.add_space(10.0);

        let q = d.wq.trim().to_lowercase();
        let shown: Vec<&World> = worlds.iter().filter(|w| q.is_empty() || format!("{} {}", w.name, w.folder).to_lowercase().contains(&q)).collect();
        if shown.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(if worlds.is_empty() { "Noch keine Welten." } else { "Keine Treffer." }).font(body(22.0)).color(pal.text2));
            if worlds.is_empty() {
                ui.label(RichText::new("Starte die Instanz und erstelle eine Welt, dann erscheint sie hier.").font(body(17.0)).color(pal.muted));
            }
        }
        let saves = self.store.dir(&d.id).ok().map(|dir| dir.join("saves"));
        for w in shown {
            self.world_row(ui, ctx, pal, w, saves.as_deref(), acts, play_disabled);
            ui.add_space(10.0);
        }
    }

    /// Eine Welt: Bild | Name + „Einzelspieler“ / zuletzt gespielt | Spielmodus | SPIELEN + Menü (Raster wie `.wrow` im Original)
    fn world_row(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, w: &World, saves: Option<&std::path::Path>, acts: &mut Vec<DAct>, play_disabled: bool) {
        const H: f32 = 84.0;
        const GAP: f32 = 16.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
        ui.painter().rect(rect, Rounding::same(14.0),
            crate::theme::with_alpha(pal.surface.r(), pal.surface.g(), pal.surface.b(), 215), Stroke::new(1.0_f32, pal.line()));

        // Weltbild (icon.png); bis es geladen ist oder wenn es fehlt: Würfel
        let ir = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 32.0), vec2(64.0, 64.0));
        let key = saves.filter(|_| w.icon_stamp > 0).map(|sv| format!("wicon:{}\u{1f}{}\u{1f}{}", sv.display(), w.folder, w.icon_stamp));
        self.paint_thumb(ui, ctx, ir, key.as_deref(), 12.0);

        // rechts: Menü-Knopf und SPIELEN
        let dots = Rect::from_center_size(pos2(rect.right() - 14.0 - 17.0, rect.center().y), vec2(34.0, 34.0));
        let play = Rect::from_min_size(pos2(dots.left() - 6.0 - 150.0, rect.center().y - 20.0), vec2(150.0, 40.0));

        // Spalten: Text (1,4) und Modus (1) teilen sich den Platz zwischen Bild und Knöpfen
        let text_x = ir.right() + GAP;
        let rem = (play.left() - text_x - 2.0 * GAP).max(200.0);
        let text_w = rem * 1.4 / 2.4;
        let mode_x = text_x + text_w + GAP;
        let mode_w = (play.left() - GAP - mode_x).max(0.0);

        // Name + „Einzelspieler“
        let tag_g = ui.painter().layout_no_wrap("Einzelspieler".into(), body(16.0), pal.muted);
        let tag_w = 20.0 + tag_g.size().x;
        let name_g = ui.painter().layout_no_wrap(w.name.clone(), body(22.0), pal.text);
        let name_max = (text_w - tag_w - 12.0).max(40.0);
        let name_w = name_g.size().x.min(name_max);
        let ny = rect.center().y - 13.0;
        ui.painter().with_clip_rect(Rect::from_min_size(pos2(text_x, rect.top()), vec2(name_max, H)))
            .galley(pos2(text_x, ny - name_g.size().y / 2.0), name_g, pal.text);
        let tx = text_x + name_w + 12.0;
        ui::icon(ui.painter(), Icon::Person, Rect::from_center_size(pos2(tx + 8.0, ny + 1.0), vec2(16.0, 16.0)), pal.muted);
        ui.painter().galley(pos2(tx + 20.0, ny + 1.0 - tag_g.size().y / 2.0), tag_g, pal.muted);

        // zuletzt gespielt
        let sub = rel_time(w.last_played);
        if !sub.is_empty() {
            ui.painter().with_clip_rect(Rect::from_min_size(pos2(text_x, rect.top()), vec2(text_w, H)))
                .text(pos2(text_x, rect.center().y + 15.0), egui::Align2::LEFT_CENTER, sub, body(16.0), pal.muted);
        }

        // Spielmodus
        let mode = mode_label(w);
        if !mode.is_empty() {
            ui::icon(ui.painter(), Icon::Grid, Rect::from_center_size(pos2(mode_x + 10.0, rect.center().y), vec2(20.0, 20.0)), pal.muted);
            ui.painter().with_clip_rect(Rect::from_min_size(pos2(mode_x, rect.top()), vec2(mode_w, H)))
                .text(pos2(mode_x + 28.0, rect.center().y), egui::Align2::LEFT_CENTER, mode, body(16.0), pal.muted);
        }

        // SPIELEN
        let en = !play_disabled;
        let mut pui = ui.child_ui(play, Layout::left_to_right(Align::Center));
        let r = ui::button_icon(&mut pui, if en { pal.green } else { pal.pill }, if en { pal.green_hover } else { pal.pill }, Icon::Play, "SPIELEN", play.size(), 12.0);
        if en && r.clicked() { acts.push(DAct::PlayWorld(w.folder.clone())); }

        // Menü
        let mresp = ui.interact(dots, ui.id().with(("wdots", &w.folder)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if mresp.hovered() { ui.painter().rect_filled(dots, Rounding::same(8.0), pal.ov(0.08)); }
        ui::icon(ui.painter(), Icon::Dots, dots.shrink(6.0), pal.text2);
        let pid = ui.make_persistent_id(("wmenu", &w.folder));
        if mresp.clicked() { ui.memory_mut(|m| m.toggle_popup(pid)); }
        egui::popup_below_widget(ui, pid, &mresp, |ui| {
            ui.set_min_width(230.0);
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let close = |ui: &mut egui::Ui| ui.memory_mut(|m| m.close_popup());
            if menu_item(ui, pal, "ORDNER ÖFFNEN", false).clicked() { acts.push(DAct::OpenWorldFolder(w.folder.clone())); close(ui); }
            if menu_item(ui, pal, "WELT LÖSCHEN", true).clicked() { acts.push(DAct::AskDeleteWorld(w.folder.clone(), w.name.clone())); close(ui); }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::rel_time_at;
    const H: u64 = 3_600_000;
    const D: u64 = 24 * H;
    #[test]
    fn relative_zeit_wie_im_original() {
        let now = 1000 * D;
        assert_eq!(rel_time_at(0, now), "");
        assert_eq!(rel_time_at(now - 5_000, now), "gerade eben");
        assert_eq!(rel_time_at(now - 61_000, now), "vor 1 Minute");
        assert_eq!(rel_time_at(now - 10 * 60_000, now), "vor 10 Minuten");
        assert_eq!(rel_time_at(now - H - 1, now), "vor 1 Stunde");
        assert_eq!(rel_time_at(now - 5 * H, now), "vor 5 Stunden");
        assert_eq!(rel_time_at(now - D, now), "gestern");
        assert_eq!(rel_time_at(now - 2 * D, now), "vorgestern");
        assert_eq!(rel_time_at(now - 5 * D, now), "vor 5 Tagen");
        assert_eq!(rel_time_at(now - 8 * D, now), "vor 1 Woche");
        assert_eq!(rel_time_at(now - 45 * D, now), "vor 1 Monat");
        assert_eq!(rel_time_at(now - 400 * D, now), "letztes Jahr");
    }
}
