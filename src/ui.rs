//! Eigene Bedienelemente und Icons (im Stil des Electron-Launchers).
use crate::theme::Palette;
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Response,
    Rounding, Sense, Shape, Stroke, Ui,
};

/// Gewählte Schrift: 0 = Pixel (Jersey/Silkscreen), 1 = Modern (Inter), 2 = Minecraft (Monocraft).
pub static FONT_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Schrift-Kennung aus den Einstellungen („pixel“, „modern“, „minecraft“) als Zahl
pub fn font_kind(id: &str) -> u8 { match id { "modern" => 1, "minecraft" => 2, _ => 0 } }
fn kind() -> usize { FONT_KIND.load(std::sync::atomic::Ordering::Relaxed) as usize }

// Die Schriften sind unterschiedlich groß gezeichnet; die Faktoren gleichen sie an die Pixel-Schrift an,
// damit Knöpfe und Zeilen in jeder Schrift gleich viel Platz brauchen.
const BODY_SCALE: [f32; 3] = [1.0, 0.72, 0.56];
const DISPLAY_SCALE: [f32; 3] = [1.0, 1.0, 1.0];

pub fn display(size: f32) -> FontId { FontId::new(size * DISPLAY_SCALE[kind().min(2)], FontFamily::Name("display".into())) }
pub fn display_bold(size: f32) -> FontId { FontId::new(size * DISPLAY_SCALE[kind().min(2)], FontFamily::Name("display-bold".into())) }
pub fn body(size: f32) -> FontId { FontId::new(size * BODY_SCALE[kind().min(2)], FontFamily::Proportional) }

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub enum Icon { Upload, Trash, Check, Ban, Left, Move, Rotate, Play, Layers, Person, Star, Sliders, Cube, Plus, Search, Dots, Down, Up, Globe, Chip, Brush, Folder, Filter, Minimize, Maximize, Restore, Close, Refresh, Grid, Swap, External }

/// Zeichnet ein Linien-Icon (24er-Raster wie die SVGs im Original) mittig in `r`.
pub fn icon(p: &Painter, ic: Icon, r: Rect, col: Color32) {
    let k = r.width().min(r.height()) / 24.0;
    let c = r.center();
    let pt = |x: f32, y: f32| pos2(c.x + (x - 12.0) * k, c.y + (y - 12.0) * k);
    let st = Stroke::new((1.9 * k).max(1.2), col);
    let line = |pts: &[(f32, f32)]| { p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st)); };
    let closed = |pts: &[(f32, f32)]| { p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st)); };
    match ic {
        Icon::Swap => {
            line(&[(20.0, 8.0), (4.0, 8.0)]);
            line(&[(8.0, 4.0), (4.0, 8.0), (8.0, 12.0)]);
            line(&[(4.0, 16.0), (20.0, 16.0)]);
            line(&[(16.0, 12.0), (20.0, 16.0), (16.0, 20.0)]);
        }
        Icon::External => {
            line(&[(11.0, 5.0), (4.0, 5.0), (4.0, 20.0), (19.0, 20.0), (19.0, 13.0)]);
            line(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
            line(&[(20.0, 4.0), (11.0, 13.0)]);
        }
        Icon::Play => { p.add(Shape::convex_polygon(vec![pt(7.0, 4.5), pt(19.0, 12.0), pt(7.0, 19.5)], col, Stroke::NONE)); }
        Icon::Layers => {
            closed(&[(12.0, 3.5), (21.0, 8.0), (12.0, 12.5), (3.0, 8.0)]);
            line(&[(3.0, 12.0), (12.0, 16.5), (21.0, 12.0)]);
            line(&[(3.0, 16.0), (12.0, 20.5), (21.0, 16.0)]);
        }
        Icon::Person => {
            p.circle_stroke(pt(12.0, 8.0), 3.6 * k, st);
            // Schultern als Bogen
            let v: Vec<Pos2> = (0..=12).map(|i| { let a = std::f32::consts::PI * (i as f32 / 12.0);
                pt(12.0 - 7.0 * a.cos(), 20.0 - 6.0 * a.sin()) }).collect();
            p.add(Shape::line(v, st));
        }
        Icon::Star => {
            let pts: Vec<Pos2> = (0..10).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 9.0 } else { 4.0 }; pt(12.0 + r * a.cos(), 12.5 + r * a.sin()) }).collect();
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Sliders => {
            line(&[(4.0, 8.0), (20.0, 8.0)]); line(&[(4.0, 16.0), (20.0, 16.0)]);
            p.circle_filled(pt(9.0, 8.0), 2.6 * k, col); p.circle_filled(pt(15.0, 16.0), 2.6 * k, col);
        }
        Icon::Cube => {
            closed(&[(12.0, 3.5), (20.0, 7.7), (20.0, 16.3), (12.0, 20.5), (4.0, 16.3), (4.0, 7.7)]);
            line(&[(4.5, 8.0), (12.0, 12.0), (19.5, 8.0)]); line(&[(12.0, 12.0), (12.0, 20.5)]);
        }
        Icon::Upload => { line(&[(12.0, 16.0), (12.0, 4.5)]); line(&[(7.0, 9.0), (12.0, 4.0), (17.0, 9.0)]); line(&[(4.5, 20.0), (19.5, 20.0)]); }
        Icon::Trash => {
            line(&[(4.0, 6.5), (20.0, 6.5)]); line(&[(9.0, 6.5), (9.0, 4.0), (15.0, 4.0), (15.0, 6.5)]);
            closed(&[(6.0, 6.5), (18.0, 6.5), (17.0, 20.0), (7.0, 20.0)]); line(&[(10.0, 10.0), (10.0, 16.5)]); line(&[(14.0, 10.0), (14.0, 16.5)]);
        }
        Icon::Check => line(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)]),
        Icon::Ban => { p.circle_stroke(pt(12.0, 12.0), 8.5 * k, st); line(&[(6.0, 6.0), (18.0, 18.0)]); }
        Icon::Left => line(&[(15.0, 5.5), (8.0, 12.0), (15.0, 18.5)]),
        Icon::Move => {
            line(&[(12.0, 3.0), (12.0, 21.0)]); line(&[(3.0, 12.0), (21.0, 12.0)]);
            line(&[(9.0, 6.0), (12.0, 3.0), (15.0, 6.0)]); line(&[(9.0, 18.0), (12.0, 21.0), (15.0, 18.0)]);
            line(&[(6.0, 9.0), (3.0, 12.0), (6.0, 15.0)]); line(&[(18.0, 9.0), (21.0, 12.0), (18.0, 15.0)]);
        }
        Icon::Rotate => {
            let v: Vec<Pos2> = (0..=14).map(|i| { let a = 0.6 + std::f32::consts::TAU * 0.78 * i as f32 / 14.0; pt(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin()) }).collect();
            p.add(Shape::line(v, st));
            line(&[(18.5, 2.5), (19.5, 7.5), (14.5, 8.0)]);
        }
        Icon::Plus => { line(&[(12.0, 5.0), (12.0, 19.0)]); line(&[(5.0, 12.0), (19.0, 12.0)]); }
        Icon::Search => { p.circle_stroke(pt(10.5, 10.5), 6.0 * k, st); line(&[(15.0, 15.0), (20.0, 20.0)]); }
        Icon::Dots => { for y in [5.5, 12.0, 18.5] { p.circle_filled(pt(12.0, y), 1.8 * k, col); } }
        Icon::Down => line(&[(6.0, 9.5), (12.0, 15.5), (18.0, 9.5)]),
        Icon::Up => line(&[(6.0, 14.5), (12.0, 8.5), (18.0, 14.5)]),
        Icon::Globe => {
            p.circle_stroke(pt(12.0, 12.0), 9.0 * k, st); line(&[(3.0, 12.0), (21.0, 12.0)]);
            let v: Vec<Pos2> = (0..=16).map(|i| { let a = std::f32::consts::TAU * i as f32 / 16.0; pt(12.0 + 4.2 * a.cos(), 12.0 + 9.0 * a.sin()) }).collect();
            p.add(Shape::line(v, st));
        }
        Icon::Chip => { closed(&[(7.0, 7.0), (17.0, 7.0), (17.0, 17.0), (7.0, 17.0)]);
            for x in [10.0, 14.0] { line(&[(x, 3.5), (x, 7.0)]); line(&[(x, 17.0), (x, 20.5)]); } }
        Icon::Brush => { line(&[(5.0, 19.0), (9.0, 18.0), (19.0, 8.0), (16.0, 5.0), (6.0, 15.0), (5.0, 19.0)]); }
        Icon::Folder => closed(&[(3.5, 6.5), (9.5, 6.5), (11.5, 8.5), (20.5, 8.5), (20.5, 18.5), (3.5, 18.5)]),
        Icon::Filter => closed(&[(4.0, 5.5), (20.0, 5.5), (14.0, 12.5), (14.0, 19.0), (10.0, 17.0), (10.0, 12.5)]),
        Icon::Minimize => line(&[(6.0, 12.0), (18.0, 12.0)]),
        Icon::Maximize => closed(&[(6.0, 6.0), (18.0, 6.0), (18.0, 18.0), (6.0, 18.0)]),
        Icon::Restore => { closed(&[(5.0, 9.0), (15.0, 9.0), (15.0, 19.0), (5.0, 19.0)]); line(&[(9.0, 9.0), (9.0, 5.0), (19.0, 5.0), (19.0, 15.0), (15.0, 15.0)]); }
        Icon::Refresh => {
            // Bogen (315° im Uhrzeigersinn) mit Pfeilspitze, wie „refresh“ im Original
            let v: Vec<Pos2> = (0..=24).map(|i| { let a = std::f32::consts::TAU * 0.875 * i as f32 / 24.0; pt(12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin()) }).collect();
            p.add(Shape::line(v, st));
            line(&[(19.0, 4.0), (19.0, 8.0), (15.0, 8.0)]);
        }
        Icon::Grid => {
            closed(&[(4.0, 5.0), (10.0, 5.0), (10.0, 11.0), (4.0, 11.0)]); closed(&[(14.0, 5.0), (20.0, 5.0), (20.0, 11.0), (14.0, 11.0)]);
            closed(&[(4.0, 15.0), (10.0, 15.0), (10.0, 19.0), (4.0, 19.0)]); closed(&[(14.0, 15.0), (20.0, 15.0), (20.0, 19.0), (14.0, 19.0)]);
        }
        Icon::Close => { line(&[(7.0, 7.0), (17.0, 17.0)]); line(&[(17.0, 7.0), (7.0, 17.0)]); }
    }
}

/// Quadratischer Icon-Knopf (Fensterknöpfe, ⋮-Menü …).
pub fn icon_button(ui: &mut Ui, pal: &Palette, ic: Icon, size: f32, hover: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect(rect, Rounding::same(8.0), if resp.hovered() { hover } else { pal.ov(0.06) }, Stroke::new(1.0_f32, pal.line()));
    icon(ui.painter(), ic, rect.shrink(size * 0.22), pal.text);
    resp
}

/// Grüner Hauptknopf; `text` in der Pixel-Schrift.
pub fn green_button(ui: &mut Ui, pal: &Palette, text: &str, size: egui::Vec2, font: f32, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { pal.pill } else if resp.hovered() { pal.green_hover } else { pal.green };
    if enabled { resp.clone().on_hover_cursor(CursorIcon::PointingHand); }
    ui.painter().rect_filled(rect, Rounding::same(7.0), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, display_bold(font), Color32::WHITE);
    resp
}

/// Grauer Knopf (Pille).
pub fn pill_button(ui: &mut Ui, pal: &Palette, text: &str, size: egui::Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(rect, Rounding::same(7.0), if resp.hovered() { pal.pill_hover } else { pal.pill });
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, display_bold(font), pal.text);
    resp
}

/// Schalter (Toggle) wie im Original.
pub fn toggle(ui: &mut Ui, pal: &Palette, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    let resp_c = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    if resp_c.clicked() { *on = !*on; resp.mark_changed(); }
    let t = ui.ctx().animate_bool(resp.id, *on);
    ui.painter().rect_filled(rect, Rounding::same(13.0), if *on { pal.green } else { pal.pill });
    let x = rect.left() + 13.0 + t * 20.0;
    ui.painter().circle_filled(pos2(x, rect.center().y), 9.0, Color32::from_rgb(15, 18, 24));
    resp
}

/// Karte mit leichtem Rand.
pub fn card(pal: &Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(crate::theme::with_alpha(pal.surface.r(), pal.surface.g(), pal.surface.b(), 215))
        .stroke(Stroke::new(1.0_f32, pal.line()))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::same(12.0))
}

pub fn heading(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).font(display_bold(22.0)).color(pal.text));
}

/// Regler wie das Eingabeelement im Original: links vom Griff grün gefüllt, rechts grau.
pub fn slider(ui: &mut Ui, pal: &Palette, value: &mut u32, min: u32, max: u32, step: u32) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click_and_drag());
    let resp_c = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    let track = egui::Rect::from_min_max(pos2(rect.left() + 8.0, rect.center().y - 4.0), pos2(rect.right() - 8.0, rect.center().y + 4.0));
    if resp_c.dragged() || resp_c.clicked() {
        if let Some(p) = resp_c.interact_pointer_pos() {
            let f = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
            let raw = min as f32 + f * (max - min) as f32;
            let v = (((raw - min as f32) / step as f32).round() as u32 * step + min).clamp(min, max);
            if v != *value { *value = v; resp.mark_changed(); }
        }
    }
    let f = ((*value as f32 - min as f32) / (max - min) as f32).clamp(0.0, 1.0);
    let x = track.left() + f * track.width();
    let p = ui.painter();
    p.rect_filled(track, Rounding::same(4.0), pal.pill_hover);
    p.rect_filled(egui::Rect::from_min_max(track.min, pos2(x, track.max.y)), Rounding::same(4.0), pal.green);
    let hot = resp_c.hovered() || resp_c.dragged();
    p.circle_filled(pos2(x, rect.center().y), if hot { 9.5 } else { 8.5 }, pal.green);
    resp
}

/// Grauer Knopf mit Symbol links vom Text.
pub fn pill_button_icon(ui: &mut Ui, pal: &Palette, ic: Icon, text: &str, size: egui::Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(rect, Rounding::same(7.0), if resp.hovered() { pal.pill_hover } else { pal.pill });
    let g = ui.painter().layout_no_wrap(text.into(), display_bold(font), pal.text);
    let total = g.size().x + 26.0;
    let x0 = rect.center().x - total / 2.0;
    icon(ui.painter(), ic, Rect::from_center_size(pos2(x0 + 9.0, rect.center().y), vec2(18.0, 18.0)), pal.text);
    ui.painter().galley(pos2(x0 + 26.0, rect.center().y - g.size().y / 2.0), g, pal.text);
    resp
}

/// Knopf mit Symbol in beliebiger Farbe (grau, rot …)
pub fn button_icon(ui: &mut Ui, fill: Color32, hover: Color32, ic: Icon, text: &str, size: egui::Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(rect, Rounding::same(7.0), if resp.hovered() { hover } else { fill });
    let g = ui.painter().layout_no_wrap(text.into(), display_bold(font), Color32::WHITE);
    let total = g.size().x + 26.0;
    let x0 = rect.center().x - total / 2.0;
    icon(ui.painter(), ic, Rect::from_center_size(pos2(x0 + 9.0, rect.center().y), vec2(18.0, 18.0)), Color32::WHITE);
    ui.painter().galley(pos2(x0 + 26.0, rect.center().y - g.size().y / 2.0), g, Color32::WHITE);
    resp
}

/// Auswahlkreis mit Beschriftung (Armstil)
pub fn radio(ui: &mut Ui, pal: &Palette, selected: bool, text: &str) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), body(20.0), pal.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let c = pos2(rect.left() + 11.0, rect.center().y);
    ui.painter().circle_filled(c, 11.0, if selected { pal.green } else { Color32::from_black_alpha(90) });
    ui.painter().circle_stroke(c, 11.0, Stroke::new(1.0_f32, if selected { pal.green } else { pal.line() }));
    if selected { ui.painter().circle_filled(c, 4.5, Color32::WHITE); }
    ui.painter().galley(pos2(rect.left() + 30.0, rect.center().y - g.size().y / 2.0), g, pal.text);
    resp
}

/// ScrollArea, deren Scrollbalken ganz rechts am Rand des Inhaltsbereichs sitzt (direkt am News-Fenster)
/// statt 40 px davor. Der Inhalt behält seine Breite.
pub fn edge_scroll<R>(ui: &mut egui::Ui, area: egui::ScrollArea, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    const EDGE: f32 = 40.0;
    let avail = ui.available_rect_before_wrap();
    let wide = Rect::from_min_max(avail.min, pos2(avail.max.x + EDGE, avail.max.y));
    let mut child = ui.child_ui(wide, egui::Layout::top_down(egui::Align::Min));
    let clip = ui.clip_rect();
    child.set_clip_rect(Rect::from_min_max(clip.min, pos2(clip.max.x.max(wide.max.x), clip.max.y)));
    child.spacing_mut().scroll.bar_outer_margin = 2.0;
    // Inhalt behält die ursprüngliche Breite (gleicher Abstand links und rechts); nur der Balken sitzt am Rand.
    let w = avail.width();
    let out = area.show(&mut child, |ui| { ui.set_max_width(w); add(ui) });
    let used = child.min_rect();
    ui.allocate_rect(Rect::from_min_max(avail.min, pos2(avail.max.x, used.max.y.max(avail.min.y))), Sense::hover());
    out
}

/// Das Aktualisieren-Icon (Kreispfeil), um `angle` (Bogenmaß, im Uhrzeigersinn) um die Mitte von `r` gedreht.
pub fn icon_rotate_angle(p: &Painter, r: Rect, col: Color32, angle: f32) {
    let k = r.width().min(r.height()) / 24.0;
    let c = r.center();
    let (sin, cos) = angle.sin_cos();
    let pt = |x: f32, y: f32| { let (dx, dy) = ((x - 12.0) * k, (y - 12.0) * k); pos2(c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos) };
    let st = Stroke::new((1.9 * k).max(1.2), col);
    let arc: Vec<Pos2> = (0..=14).map(|i| { let a = 0.6 + std::f32::consts::TAU * 0.78 * i as f32 / 14.0; pt(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin()) }).collect();
    p.add(Shape::line(arc, st));
    p.add(Shape::line([(18.5, 2.5), (19.5, 7.5), (14.5, 8.0)].iter().map(|&(x, y)| pt(x, y)).collect(), st));
}

// ---------- Dropdowns, Dialoge, Eingabefelder (Aussehen wie im Original) ----------

/// Dropdown wie im Original: dunkler Knopf mit Pfeil, geöffnet mit hellem Rand; die Liste ist hellgrau mit blauer Markierung.
pub fn combo(ui: &mut Ui, pal: &Palette, id: impl std::hash::Hash, width: f32, height: f32, text: &str, items: &[String], sel: usize) -> Option<usize> {
    let id = ui.make_persistent_id(id);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let open = ui.memory(|m| m.is_popup_open(id));
    if resp.clicked() { ui.memory_mut(|m| m.toggle_popup(id)); }
    let (fill, stroke, rnd) = if open {
        (Color32::from_black_alpha(120), Stroke::new(2.0_f32, pal.text), 12.0)
    } else {
        (Color32::from_black_alpha(if resp.hovered() { 140 } else { 110 }), Stroke::new(1.0_f32, pal.line()), 8.0)
    };
    ui.painter().rect(rect, Rounding::same(rnd), fill, stroke);
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 30.0, rect.max.y)));
    clip.text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, text, body(19.0), pal.text);
    icon(ui.painter(), Icon::Down, Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(14.0, 14.0)), pal.text);

    let mut picked = None;
    if open {
        let area = egui::Area::new(id.with("list")).order(egui::Order::Foreground).fixed_pos(rect.left_bottom() + vec2(0.0, 6.0)).show(ui.ctx(), |ui| {
            egui::Frame::none()
                .fill(Color32::from_rgb(189, 189, 189)).stroke(Stroke::new(1.0_f32, Color32::from_rgb(150, 150, 150)))
                .rounding(Rounding::same(8.0)).inner_margin(egui::Margin::same(5.0))
                .shadow(egui::epaint::Shadow { offset: vec2(0.0, 6.0), blur: 18.0, spread: 0.0, color: Color32::from_black_alpha(110) })
                .show(ui, |ui| {
                    ui.set_width(width - 10.0);
                    egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let any_hover = ui.ui_contains_pointer();
                        for (i, it) in items.iter().enumerate() {
                            let (r, rs) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                            let hot = rs.hovered() || (i == sel && !any_hover);
                            if hot { ui.painter().rect_filled(r, Rounding::same(5.0), Color32::from_rgb(154, 196, 255)); }
                            ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, it, body(19.0), if hot { Color32::from_rgb(25, 30, 40) } else { Color32::WHITE });
                            if rs.clicked() { picked = Some(i); }
                        }
                    });
                });
        });
        let ctx = ui.ctx().clone();
        // Tooltip-Ebenen nehmen keine Klicks an, deshalb Foreground und immer ganz nach oben
        ctx.move_to_top(area.response.layer_id);
        let outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx.input(|i| i.pointer.interact_pos()).map_or(false, |p| !area.response.rect.contains(p) && !rect.contains(p));
        if picked.is_some() || outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) { ui.memory_mut(|m| m.close_popup()); }
    }
    picked
}

/// Dialog wie im Original: abgedunkelter Hintergrund, mittig eine abgerundete Karte mit Titel (und optional Schließen-Kreuz).
/// Gibt das Ergebnis des Inhalts und „geschlossen über Kreuz / Esc“ zurück.
pub fn modal<R>(ctx: &egui::Context, pal: &Palette, title: &str, width: f32, closable: bool, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("modal-scrim")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
        ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(140));
    });
    let mut closed = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let out = egui::Area::new(egui::Id::new("modal-win")).order(egui::Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        egui::Frame::none()
            .fill(pal.surface).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(16.0))
            .shadow(egui::epaint::Shadow { offset: vec2(0.0, 12.0), blur: 40.0, spread: 0.0, color: Color32::from_black_alpha(140) })
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let hh = if closable { 66.0 } else { 62.0 };
                let (hr, _) = ui.allocate_exact_size(vec2(width, hh), Sense::hover());
                ui.painter().text(pos2(hr.left() + 28.0, hr.center().y + if closable { 0.0 } else { 4.0 }), Align2::LEFT_CENTER, title.to_uppercase(), display_bold(if closable { 14.0 } else { 13.0 }), pal.text);
                if closable {
                    let xr = Rect::from_center_size(pos2(hr.right() - 30.0, hr.center().y), vec2(32.0, 32.0));
                    let xresp = ui.interact(xr, egui::Id::new("modal-x"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if xresp.hovered() { ui.painter().rect_filled(xr, Rounding::same(8.0), pal.ov(0.08)); }
                    icon(ui.painter(), Icon::Close, xr.shrink(9.0), pal.text2);
                    if xresp.clicked() { closed = true; }
                    ui.painter().line_segment([hr.left_bottom(), hr.right_bottom()], Stroke::new(1.0_f32, pal.line()));
                }
                egui::Frame::none().inner_margin(egui::Margin { left: 28.0, right: 28.0, top: if closable { 20.0 } else { 0.0 }, bottom: 26.0 }).show(ui, |ui| {
                    ui.set_width(width - 56.0);
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    add(ui)
                }).inner
            }).inner
    });
    (out.inner, closed)
}

/// Kleine Beschriftung über einem Feld („NAME“).
pub fn caps_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(egui::RichText::new(text).font(display(11.0)).color(pal.text2));
    ui.add_space(2.0);
}

/// Trennlinie über die ganze Breite des Dialogs.
pub fn divider_full(ui: &mut Ui, pal: &Palette) {
    let r = ui.available_rect_before_wrap();
    let y = ui.cursor().top();
    ui.painter().line_segment([pos2(r.left() - 28.0, y), pos2(r.right() + 28.0, y)], Stroke::new(1.0_f32, pal.line()));
    ui.add_space(1.0);
}

/// Eingabefeld wie im Original (abgerundet, dunkel, heller Rahmen im Fokus). `select_all`: beim ersten Anzeigen fokussieren und alles markieren.
pub fn field(ui: &mut Ui, pal: &Palette, id: impl std::hash::Hash, text: &mut String, hint: &str, width: f32, lead: Option<Icon>, select_all: bool) -> Response {
    let id = ui.make_persistent_id(id);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let bg = ui.painter().add(Shape::Noop);
    let pad = if lead.is_some() { 40.0 } else { 14.0 };
    let mut inner = ui.child_ui(Rect::from_min_max(pos2(rect.left() + pad, rect.top()), pos2(rect.right() - 14.0, rect.bottom())), egui::Layout::left_to_right(egui::Align::Center));
    let out = egui::TextEdit::singleline(text).id(id)
        .hint_text(egui::RichText::new(hint).color(pal.muted)).frame(false).margin(vec2(0.0, 0.0))
        .desired_width(rect.width() - pad - 14.0).show(&mut inner);
    if select_all {
        out.response.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), id);
        }
    }
    let focus = out.response.has_focus();
    ui.painter().set(bg, Shape::Rect(egui::epaint::RectShape::new(
        rect, Rounding::same(if focus { 12.0 } else { 10.0 }), Color32::from_black_alpha(90),
        if focus { Stroke::new(2.0_f32, pal.text) } else { Stroke::new(1.0_f32, pal.line()) },
    )));
    if let Some(ic) = lead { icon(ui.painter(), ic, Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(18.0, 18.0)), pal.muted); }
    out.response
}

/// Kästchen mit grünem Haken.
pub fn checkbox(ui: &mut Ui, pal: &Palette, on: &mut bool, label: &str) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let resp_c = resp.clone().on_hover_cursor(CursorIcon::PointingHand);
    if resp_c.clicked() { *on = !*on; resp.mark_changed(); }
    let b = Rect::from_min_size(rect.left_top() + vec2(0.0, 1.0), vec2(26.0, 26.0));
    ui.painter().rect(b, Rounding::same(7.0), if *on { pal.green } else { pal.ov(0.06) }, Stroke::new(1.0_f32, if *on { pal.green } else { pal.line() }));
    if *on { icon(ui.painter(), Icon::Check, b.shrink(5.0), Color32::WHITE); }
    ui.painter().text(pos2(b.right() + 12.0, rect.center().y), Align2::LEFT_CENTER, label, body(16.0), pal.text);
    resp
}

/// Roter Knopf (Löschen).
pub fn red_button(ui: &mut Ui, pal: &Palette, text: &str, size: egui::Vec2, font: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { pal.red.gamma_multiply(1.15) } else { pal.red };
    ui.painter().rect_filled(rect, Rounding::same(7.0), fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, display_bold(font), Color32::WHITE);
    resp
}

/// Knopfzeile am rechten Rand (der erste Knopf steht ganz rechts).
pub fn footer<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        add(ui)
    }).inner
}

/// Pause der Animationen: Beginn (falls gerade pausiert) und bisher insgesamt pausierte Zeit.
#[derive(Clone, Copy, Default)]
struct AnimClock { since: Option<f64>, lost: f64, seen: bool }

fn anim_clock(ctx: &egui::Context) -> AnimClock {
    ctx.data(|d| d.get_temp(egui::Id::new("anim-clock"))).unwrap_or_default()
}

/// So lange nach dem Start braucht es nach einem kurzen Fokus-Wackler keinen Klick.
const STARTUP_SECS: f64 = 3.0;

/// Einmal am Anfang jedes Bildes: Fokusverlust/Minimieren pausiert, erst ein Klick ins Fenster setzt fort.
pub fn update_anim_clock(ctx: &egui::Context) {
    let mut c = anim_clock(ctx);
    let (now, away, click) = ctx.input(|i| {
        let v = i.viewport();
        (i.time, !v.focused.unwrap_or(true) || v.minimized.unwrap_or(false), i.pointer.any_pressed())
    });
    // Beim Programmstart meldet das System den Fokus oft erst etwas später: Animationen laufen trotzdem los.
    c.seen |= !away;
    match c.since {
        None if away && c.seen => c.since = Some(now),
        Some(t) if !away && (click || t < STARTUP_SECS) => { c.lost += now - t; c.since = None; }
        _ => {}
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("anim-clock"), c));
}

/// Laufen die Animationen gerade?
pub fn window_active(ctx: &egui::Context) -> bool { anim_clock(ctx).since.is_none() }

/// Uhr für Animationen: steht während der Pause still und springt danach nicht.
pub fn anim_time(ctx: &egui::Context) -> f64 {
    let c = anim_clock(ctx);
    c.since.unwrap_or_else(|| ctx.input(|i| i.time)) - c.lost
}

/// Nächstes Animationsbild anfordern – im Hintergrund nicht, um Ressourcen zu sparen.
pub fn anim_repaint(ctx: &egui::Context, after: std::time::Duration) {
    if window_active(ctx) { ctx.request_repaint_after(after); }
}

#[cfg(test)]
mod anim_tests {
    use super::*;

    #[test]
    fn erst_klick_setzt_fort() {
        let ctx = egui::Context::default();
        let frame = |time: f64, focused: bool, events: Vec<egui::Event>| {
            let mut raw = egui::RawInput { time: Some(time), events, ..Default::default() };
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().focused = Some(focused);
            let _ = ctx.run(raw, |ctx| update_anim_clock(ctx));
            window_active(&ctx)
        };
        let pos = egui::pos2(5.0, 5.0);
        // Start: noch kein Fokus, kurzer Wackler -> läuft ohne Klick
        assert!(frame(0.0, false, vec![]));
        assert!(frame(0.5, true, vec![]));
        assert!(!frame(1.0, false, vec![]));
        assert!(frame(1.5, true, vec![]));
        assert!(!frame(5.0, false, vec![]));
        // Maus drüber und auch wieder Fokus: bleibt pausiert
        assert!(!frame(6.0, true, vec![egui::Event::PointerMoved(pos)]));
        assert_eq!(anim_time(&ctx), 4.5);
        assert!(frame(9.0, true, vec![egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]));
        assert_eq!(anim_time(&ctx), 4.5);
    }
}
