//! Versionsübersicht (Tabelle) und das Fenster „Version wechseln“, aufgebaut wie bei Modrinth.
use super::detail_ui::search_box;
use super::*;
use crate::mdview::{self, Block};
use crate::modhub::{self, PType, Ver};
use std::collections::HashSet;

pub struct SwitchDlg {
    inst: String,
    mc: String,
    ty: PType,
    pid: String,
    title: String,
    icon: Option<String>,
    /// (alle Versionen, SHA-1 der installierten Dateien)
    data: Option<Result<(Vec<Ver>, HashSet<String>), String>>,
    sel: String,
    query: String,
    show_all: bool,
    busy: bool,
    error: Option<String>,
    /// geparster Changelog der gewählten Version
    log: (String, Vec<Block>),
}

/// Runde Marke R / B / A
fn badge(p: &egui::Painter, pal: &Palette, c: egui::Pos2, kind: &str) {
    let (t, col) = match kind { "release" => ("R", pal.green), "beta" => ("B", Color32::from_rgb(230, 170, 70)), _ => ("A", pal.err_text) };
    p.circle_filled(c, 15.0, col.gamma_multiply(0.18));
    p.text(c, Align2::CENTER_CENTER, t, display_bold(11.0), col);
}

fn icon_button(ui: &mut egui::Ui, pal: &Palette, rect: Rect, id: impl std::hash::Hash, ic: Icon, col: Color32, tip: &str) -> bool {
    let r = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    if r.hovered() { ui.painter().rect_filled(rect, Rounding::same(8.0), pal.ov(0.08)); }
    ui::icon(ui.painter(), ic, rect.shrink(7.0), col);
    r.clicked()
}

fn date(ts_ms: u64) -> String {
    // Tage seit 1970 in Jahr/Monat/Tag umrechnen
    let z = (ts_ms / 86_400_000) as i64 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:02}.{:02}.{}", doy - (153 * mp + 2) / 5 + 1, m, yoe + era * 400 + i64::from(m <= 2))
}

/// Tabelle wie bei Modrinth. Gibt die angeklickte Version (ID) zurück.
pub fn version_table(ui: &mut egui::Ui, pal: &Palette, list: &[Ver], have: &HashSet<String>, installed: bool, can_switch: bool, busy: bool, web: &str) -> Option<String> {
    let mut picked = None;
    ui::card(pal).show(ui, |ui| {
        let w = ui.available_width();
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 0.0;
        // bei wenig Platz entfallen Downloads und Datum
        let wide = w >= 640.0;
        let cols: &[(f32, &str)] = if wide { &[(0.0, "Version"), (0.30, "Spielversion"), (0.48, "Plattform"), (0.64, "Veröffentlicht"), (0.80, "Downloads")] } else { &[(0.0, "Version"), (0.45, "Spielversion"), (0.66, "Plattform")] };
        let (head, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        for (f, t) in cols { ui.painter().text(pos2(head.left() + w * f + 6.0, head.center().y), Align2::LEFT_CENTER, *t, body(17.0), pal.muted); }
        for v in list {
            let (r, _) = ui.allocate_exact_size(vec2(w, 58.0), Sense::hover());
            if !ui.is_rect_visible(r) { continue; }
            if ui.rect_contains_pointer(r) { ui.painter().rect_filled(r, Rounding::same(8.0), pal.ov(0.03)); }
            ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, pal.line()));
            let y = r.center().y;
            badge(ui.painter(), pal, pos2(r.left() + 22.0, y), &v.kind);
            let cell = |i: usize, text: String, col: Color32, dx: f32| {
                let x = r.left() + w * cols[i].0 + dx;
                let end = cols.get(i + 1).map_or(r.right() - 84.0, |c| r.left() + w * c.0) - 8.0;
                ui.painter().with_clip_rect(Rect::from_min_max(pos2(x, r.top()), pos2(end.max(x), r.bottom())).intersect(ui.clip_rect()))
                    .text(pos2(x, y), Align2::LEFT_CENTER, text, body(19.0), col);
            };
            cell(0, if v.number.is_empty() { v.name.clone() } else { v.number.clone() }, pal.text, 48.0);
            let more = v.game_versions.len().saturating_sub(1);
            let game = v.game_versions.last().cloned().unwrap_or_default();
            cell(1, if more > 0 { format!("{game}  +{more}") } else { game }, pal.text2, 6.0);
            cell(2, v.loaders.join(", "), pal.text2, 6.0);
            if wide {
                cell(3, super::hub_ui::rel_long(v.published), pal.muted, 6.0);
                cell(4, super::hub_ui::fmt_count(v.downloads), pal.muted, 6.0);
            }
            let ext = Rect::from_center_size(pos2(r.right() - 20.0, y), vec2(32.0, 32.0));
            let act = ext.translate(vec2(-38.0, 0.0));
            if icon_button(ui, pal, ext, ("web", &v.id), Icon::External, pal.text2, "Auf Modrinth öffnen") { crate::util::open_url(&format!("{web}/version/{}", v.id)); }
            if have.contains(&v.sha1) {
                ui::icon(ui.painter(), Icon::Check, act.shrink(7.0), pal.muted);
            } else if can_switch && !busy {
                let (ic, tip) = if installed { (Icon::Swap, "Zu dieser Version wechseln") } else { (Icon::Down, "Diese Version installieren") };
                if icon_button(ui, pal, act, ("switch", &v.id), ic, pal.green, tip) { picked = Some(v.id.clone()); }
            }
        }
    });
    picked
}

impl App {
    pub(super) fn open_switch(&mut self, ctx: &egui::Context, inst: &str, pid: &str, ty: PType, title: String, icon: Option<String>) {
        let (Some(i), Ok(dir)) = (self.store.get(inst), self.store.dir(inst)) else { return };
        let mc = i.mc_version.clone();
        self.switch = Some(SwitchDlg { inst: inst.into(), mc, ty, pid: pid.into(), title, icon, data: None, sel: String::new(), query: String::new(), show_all: false, busy: false, error: None, log: Default::default() });
        let (tx, ctx, pid) = (self.tx.clone(), ctx.clone(), pid.to_string());
        std::thread::spawn(move || {
            let res = modhub::all_versions(&pid).map(|v| (v, modhub::installed_hashes(&dir, ty))).map_err(|e| e.to_string());
            let _ = tx.send(Msg::SwitchVers { pid, res });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_switch_vers(&mut self, pid: String, res: Result<(Vec<Ver>, HashSet<String>), String>) {
        let Some(d) = self.switch.as_mut().filter(|d| d.pid == pid) else { return };
        if let Ok((list, have)) = &res {
            // vorausgewählt: die neueste passende Version, die noch nicht installiert ist
            d.sel = list.iter().find(|v| !have.contains(&v.sha1) && modhub::compatible(v, &d.mc, d.ty)).map(|v| v.id.clone()).unwrap_or_default();
        }
        d.data = Some(res);
    }

    pub(super) fn on_switch_done(&mut self, ctx: &egui::Context, pid: String, res: Result<Vec<String>, String>) {
        let Some(d) = self.switch.as_mut().filter(|d| d.pid == pid) else { return };
        d.busy = false;
        match res {
            Err(e) => d.error = Some(e),
            Ok(_) => {
                let inst = d.inst.clone();
                self.switch = None;
                self.mark_installed(ctx, &pid);
                if self.detail.as_ref().is_some_and(|x| x.id == inst) { self.detail_reload_content(ctx, &inst); }
                self.say("Version gewechselt.".to_string(), false);
            }
        }
    }

    pub(super) fn switch_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.switch.take() else { return };
        let pal = self.pal.clone();
        let screen = ctx.screen_rect();
        let size = vec2((screen.width() - 60.0).min(920.0), (screen.height() - 60.0).min(660.0));
        let rect = Rect::from_center_size(screen.center(), size);
        let mut close = !d.busy && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut start = false;

        egui::Area::new(egui::Id::new("switch-dlg")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            // abgedunkelter Hintergrund, fängt Klicks ab
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(170));
            ui.painter().rect(rect, Rounding::same(14.0), pal.surface, Stroke::new(1.0_f32, pal.ov(0.2)));
            let line = Stroke::new(1.0_f32, pal.line());
            let (top, bottom, split) = (rect.top() + 76.0, rect.bottom() - 70.0, rect.left() + 270.0);
            ui.painter().line_segment([pos2(rect.left(), top), pos2(rect.right(), top)], line);
            ui.painter().line_segment([pos2(rect.left(), bottom), pos2(rect.right(), bottom)], line);
            ui.painter().line_segment([pos2(split, top), pos2(split, bottom)], line);

            // Kopf
            let ir = Rect::from_min_size(rect.min + vec2(18.0, 14.0), vec2(48.0, 48.0));
            self.paint_thumb(ui, ctx, ir, d.icon.as_deref(), 10.0);
            ui.painter().text(pos2(ir.right() + 14.0, ir.center().y - 10.0), Align2::LEFT_CENTER, "Version wechseln", body(26.0), pal.text);
            ui.painter().text(pos2(ir.right() + 14.0, ir.center().y + 14.0), Align2::LEFT_CENTER, &d.title, body(17.0), pal.muted);
            let x = Rect::from_center_size(pos2(rect.right() - 34.0, ir.center().y), vec2(34.0, 34.0));
            if !d.busy && icon_button(ui, &pal, x, "x", Icon::Close, pal.text2, "Schließen") { close = true; }

            let body_rect = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), bottom));
            let (list, have) = match &d.data {
                Some(Ok((l, h))) if !l.is_empty() => (l, h),
                other => {
                    let t = match other { None => "Lädt …".to_string(), Some(Err(e)) => format!("Versionen konnten nicht geladen werden. {e}"), _ => "Keine Versionen gefunden.".to_string() };
                    ui.painter().text(body_rect.center(), Align2::CENTER_CENTER, t, body(19.0), pal.muted);
                    let mut c = ui.child_ui(Rect::from_min_size(pos2(rect.right() - 160.0, bottom + 16.0), vec2(140.0, 38.0)), Layout::left_to_right(Align::Center));
                    if ui::pill_button(&mut c, &pal, "ABBRECHEN", vec2(140.0, 38.0), 11.0).clicked() { close = true; }
                    return;
                }
            };
            let current = list.iter().find(|v| have.contains(&v.sha1));

            // Links: Suche und Liste
            let mut left = ui.child_ui(Rect::from_min_max(pos2(rect.left() + 14.0, top + 14.0), pos2(split - 14.0, bottom - 46.0)), Layout::top_down(Align::Min));
            search_box(&mut left, &pal, &mut d.query, "Version suchen …", 242.0);
            left.add_space(8.0);
            let q = d.query.to_lowercase();
            egui::ScrollArea::vertical().id_source("switch-list").auto_shrink([false, false]).show(&mut left, |ui| {
                for v in list.iter().filter(|v| (d.show_all || modhub::compatible(v, &d.mc, d.ty) || have.contains(&v.sha1)) && v.number.to_lowercase().contains(&q)) {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                    if d.sel == v.id { ui.painter().rect_filled(r, Rounding::same(10.0), pal.green.gamma_multiply(0.22)); }
                    else if resp.hovered() { ui.painter().rect_filled(r, Rounding::same(10.0), pal.ov(0.05)); }
                    badge(ui.painter(), &pal, pos2(r.left() + 24.0, r.center().y), &v.kind);
                    let cur = have.contains(&v.sha1);
                    let clip = Rect::from_min_max(r.min, pos2(r.right() - if cur { 72.0 } else { 6.0 }, r.bottom())).intersect(ui.clip_rect());
                    ui.painter().with_clip_rect(clip).text(pos2(r.left() + 48.0, r.center().y), Align2::LEFT_CENTER, &v.number, body(19.0), pal.text);
                    if cur { ui.painter().text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, "Aktuell", body(16.0), pal.muted); }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !d.busy { d.sel = v.id.clone(); d.error = None; }
                }
            });
            let all = Rect::from_min_max(pos2(rect.left() + 14.0, bottom - 40.0), pos2(split - 14.0, bottom - 8.0));
            let mut c = ui.child_ui(all, Layout::left_to_right(Align::Center));
            if ui::pill_button(&mut c, &pal, if d.show_all { "NUR KOMPATIBLE ZEIGEN" } else { "INKOMPATIBLE ANZEIGEN" }, all.size(), 10.0).clicked() { d.show_all = !d.show_all; }

            let sel = list.iter().find(|v| v.id == d.sel);
            // Rechts: Changelog der gewählten Version
            let mut right = ui.child_ui(Rect::from_min_max(pos2(split + 18.0, top + 12.0), pos2(rect.right() - 12.0, bottom - 4.0)), Layout::top_down(Align::Min));
            right.set_clip_rect(Rect::from_min_max(pos2(split, top), pos2(rect.right(), bottom)));
            let mut warn = "Ein Versionswechsel kann die Instanz beschädigen. Lies den Changelog und sichere vorher.";
            if let Some(v) = sel {
                if d.log.0 != v.id { d.log = (v.id.clone(), mdview::parse(&v.changelog)); }
                if !modhub::compatible(v, &d.mc, d.ty) { warn = "Diese Version passt nicht zu deiner Instanz."; }
                right.horizontal(|ui| {
                    ui.label(RichText::new(&v.number).font(body(26.0)).color(pal.text));
                    let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                    badge(ui.painter(), &pal, r.center(), &v.kind);
                    ui.label(RichText::new(date(v.published)).font(body(18.0)).color(pal.muted));
                });
                right.label(RichText::new(format!("Changelog  ·  {} {}", v.loaders.join(", "), v.game_versions.last().cloned().unwrap_or_default())).font(body(17.0)).color(pal.muted));
                right.separator();
                egui::ScrollArea::vertical().id_source(("switch-log", &v.id)).auto_shrink([false, false]).show(&mut right, |ui| {
                    if d.log.1.is_empty() { ui.label(RichText::new("Kein Changelog angegeben.").font(body(19.0)).color(pal.muted)); }
                    mdview::render(ui, &pal, &d.log.1, &|k: &str| self.img_sized(ctx, k));
                });
            }

            // Fuß: Warnung, Abbrechen, Wechseln
            let msg = d.error.as_deref().unwrap_or(warn);
            let col = if d.error.is_some() { pal.err_text } else { Color32::from_rgb(230, 170, 70) };
            let mut note = ui.child_ui(Rect::from_min_max(pos2(rect.left() + 20.0, bottom + 12.0), pos2(rect.right() - 420.0, rect.bottom() - 8.0)), Layout::left_to_right(Align::Center));
            note.add(egui::Label::new(RichText::new(msg).font(body(17.0)).color(col)).wrap(true));
            let mut btns = ui.child_ui(Rect::from_min_max(pos2(rect.right() - 406.0, bottom + 16.0), pos2(rect.right() - 18.0, bottom + 54.0)), Layout::right_to_left(Align::Center));
            let target = sel.filter(|v| !have.contains(&v.sha1));
            let label = match (target, current) {
                _ if d.busy => "LÄDT …".to_string(),
                (None, _) => "INSTALLIERT".to_string(),
                (Some(v), Some(c)) if v.published < c.published => format!("DOWNGRADE AUF {}", v.number),
                (Some(v), Some(_)) => format!("UPDATE AUF {}", v.number),
                (Some(v), None) => format!("INSTALLIEREN {}", v.number),
            };
            let short: String = label.chars().take(26).collect();
            if ui::green_button(&mut btns, &pal, &short, vec2(250.0, 38.0), 11.0, target.is_some() && !d.busy).clicked() { start = true; }
            if !d.busy && ui::pill_button(&mut btns, &pal, "ABBRECHEN", vec2(128.0, 38.0), 11.0).clicked() { close = true; }
        });

        if start {
            if let Ok(dir) = self.store.dir(&d.inst) {
                d.busy = true;
                d.error = None;
                let (tx, ctx, pid, version, mc, ty) = (self.tx.clone(), ctx.clone(), d.pid.clone(), d.sel.clone(), d.mc.clone(), d.ty);
                std::thread::spawn(move || {
                    let res = modhub::install_version(&dir, &pid, &version, &mc, ty).map_err(|e| e.to_string());
                    let _ = tx.send(Msg::SwitchDone { pid, res });
                    ctx.request_repaint();
                });
            }
        }
        if close { ctx.request_repaint(); } else { self.switch = Some(d); }
    }
}
