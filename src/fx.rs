//! Hintergrund-Effekte (Sterne, Matrix, Gitter) – Port von makeStars() & Co. aus appearance.js.
//! Der Effekt rechnet in einer "virtuellen" Größe und wird auf das Zielrechteck skaliert. So sieht die
//! kleine Vorschau in den Optionen genauso aus wie der echte Hintergrund.
use crate::theme::Palette;
use crate::ui::display;
use eframe::egui::{self, epaint::{Mesh, TextShape}, vec2, Color32, Galley, Painter, Pos2, Rect, Rounding, Shape, Stroke};
use rand::Rng;
use std::cell::{Cell, RefCell};
use std::sync::Arc;

struct Star { x: f32, y: f32, s: f32, v: f32, a: f32, ph: f32, hi: bool }
/// Eine Spalte fallender Zeichen (Matrix).
struct Col { speed: f32, len: usize, y: f32, delay: f32, lv: Vec<i8>, glyph: Vec<u8> }

const GLYPHS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!\"#$%&'()*+,-./:;<=>?@[\\]^_{|}~";
const LEVELS: i8 = 10; // Helligkeitsstufen des Schweifs (LEVELS = Kopf des Stroms)
const SWAP_EVERY: f32 = 0.04; // alle 40 ms würfeln alle Zeichen neu
const PULSE: f32 = 0.09; // wie stark der Schein beim Atmen heller wird

pub struct Fx {
    t: f32,
    size: (f32, f32),
    stars: Vec<Star>,
    cols: Vec<Col>,
    rows: usize,
    cell: f32,
    acc: f32,
    atlas: RefCell<Option<Vec<Arc<Galley>>>>,
    /// fertig gerechneter Hintergrund (mit Dithering gegen sichtbare Helligkeitsstufen).
    /// Zwei Bilder (Schein ruhig / hell), zwischen denen überblendet wird: so atmet er stufenlos.
    bg: RefCell<Option<(BgKey, egui::TextureHandle, egui::TextureHandle)>>,
    bg_pending: Cell<Option<(BgKey, f32)>>,
}

type BgKey = (u32, u32, [u8; 4], [u8; 3], u32, u8);

/// Virtuelle Größe der Vorschau-Karten.
pub const PREVIEW_SIZE: (f32, f32) = (900.0, 495.0);

fn rnd(a: f32, b: f32) -> f32 { rand::thread_rng().gen_range(a..b) }
fn rgba(c: [u8; 3], a: f32) -> Color32 { crate::theme::with_alpha(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8) }

fn shuffle(c: &mut Col) {
    let n = GLYPHS.chars().count();
    for g in c.glyph.iter_mut() { *g = rand::thread_rng().gen_range(0..n) as u8; }
}

fn new_col(c: &mut Col, first: bool, rows: usize) {
    c.speed = rnd(3.5, 9.0); // Zellen pro Sekunde
    c.len = rnd(8.0, 24.0).round() as usize;
    c.y = if first { -rnd(0.0, rows as f32 * 1.4) } else { -rnd(0.0, 6.0) };
    c.delay = if first { 0.0 } else { rnd(0.0, 1.2) };
    c.lv = (0..c.len).map(|i| {
        if i == 0 { return LEVELS; }
        let t = (1.0 - i as f32 / c.len as f32).powf(1.8);
        if t < 0.07 { -1 } else { ((t * LEVELS as f32).floor() as i8).min(LEVELS - 1) }
    }).collect();
}

/// Gleichmäßiges Rauschen 0..1 pro Pixel (Hash)
fn hash01(x: u32, y: u32, s: u32) -> f32 {
    let mut h = x.wrapping_mul(0x9E3779B1) ^ y.wrapping_mul(0x85EBCA6B) ^ s.wrapping_mul(0xC2B2AE35);
    h ^= h >> 15; h = h.wrapping_mul(0x2C1B3C6D); h ^= h >> 12; h = h.wrapping_mul(0x297A2D39); h ^= h >> 15;
    (h & 0xFFFFFF) as f32 / 16777216.0
}

impl Fx {
    /// Hintergrund (Grundfarbe + Lichtschein) in voller Auflösung, mit Dithering. 8 Bit pro Kanal zeigen sonst sichtbare Ringe.
    fn make_glow_image(w: usize, h: usize, base: [u8; 3], glows: &[([f32; 2], f32, [u8; 3], f32)], seed: u32) -> egui::ColorImage {
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let mut c = [base[0] as f32, base[1] as f32, base[2] as f32];
                for &(ctr, r, rgb, a0) in glows {
                    let d = ((x as f32 - ctr[0]).powi(2) + (y as f32 - ctr[1]).powi(2)).sqrt() / r;
                    // Verlauf wie createRadialGradient: Mitte a0, bei 50 % a0*0,4, außen 0
                    let a = if d >= 1.0 { 0.0 } else if d <= 0.5 { a0 + (a0 * 0.4 - a0) * (d / 0.5) } else { a0 * 0.4 * (1.0 - (d - 0.5) / 0.5) };
                    for k in 0..3 { c[k] = c[k] * (1.0 - a) + rgb[k] as f32 * a; }
                }
                // Dreiecks-Rauschen von ±1 Stufe vor dem Runden
                let n = hash01(x as u32, y as u32, seed) + hash01(x as u32, y as u32, seed + 1) - 1.0;
                let q = |v: f32| (v + n).round().clamp(0.0, 255.0) as u8;
                px.push(Color32::from_rgb(q(c[0]), q(c[1]), q(c[2])));
            }
        }
        egui::ColorImage { size: [w, h], pixels: px }
    }

    /// Zeichnet den vorgerechneten Hintergrund; beim Ändern der Fenstergröße bleibt kurz das alte Bild (gestreckt), dann wird neu gerechnet.
    fn draw_glow_bg(&self, painter: &Painter, rect: Rect, base: Color32, glow: Option<(f32, f32, [u8; 3], f32)>, tag: u8) {
        let ppp = painter.ctx().pixels_per_point();
        let (w, h) = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);
        let g = glow.map(|(fx, fy, rgb, a)| (rgb, (a * 1000.0) as u32, fx, fy));
        let key: BgKey = (w, h, [base.r(), base.g(), base.b(), tag], g.map(|g| g.0).unwrap_or([0; 3]), g.map(|g| g.1).unwrap_or(0), 0);
        let mut cur = self.bg.borrow_mut();
        let need = match &*cur { Some((k, _, _)) => *k != key, None => true };
        if need {
            let rebuild_now = match (&*cur, self.bg_pending.get()) {
                (None, _) => true,
                (Some(_), Some((pk, since))) if pk == key => self.t - since > 0.3,
                _ => { self.bg_pending.set(Some((key, self.t))); false }
            };
            if rebuild_now {
                let mut glows = vec![];
                let mut bright = vec![];
                if let Some((fx, fy, rgb, a)) = glow {
                    let (ctr, m) = ([fx * w as f32, fy * h as f32], w.max(h) as f32);
                    glows.push((ctr, m * 0.42, rgb, a));
                    bright = glows.clone();
                    bright.push((ctr, m * 0.45, rgb, a * PULSE));
                }
                let load = |name: &str, g: &[_], seed: u32| {
                    let img = Self::make_glow_image(w as usize, h as usize, [base.r(), base.g(), base.b()], g, seed);
                    painter.ctx().load_texture(name, img, egui::TextureOptions::NEAREST)
                };
                *cur = Some((key, load("fx-bg", &glows, 1), load("fx-bg-hell", &bright, 3)));
                self.bg_pending.set(None);
            }
        }
        if let Some((_, calm, bright)) = &*cur {
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(calm.id(), rect, uv, Color32::WHITE);
            // Deckkraft des hellen Bilds: 256 Stufen, zusammen mit dem Rauschen ohne sichtbare Sprünge
            let v = ((0.5 + 0.5 * (self.t * 1.4).sin()) * 255.0).round() as u8;
            painter.image(bright.id(), rect, uv, Color32::from_rgba_premultiplied(v, v, v, v));
        } else {
            painter.rect_filled(rect, 0.0, base);
        }
    }

    pub fn new() -> Self { Self { t: 0.0, size: (0.0, 0.0), stars: vec![], cols: vec![], rows: 0, cell: 14.0, acc: 0.0, atlas: RefCell::new(None), bg: RefCell::new(None), bg_pending: Cell::new(None) } }

    /// Effekt für eine Vorschau-Karte: sofort mit Sternen/Tropfen gefüllt (steht still, bis `update` aufgerufen wird).
    pub fn preview(kind: &str) -> Self {
        let mut f = Self::new();
        f.cell = 26.0; // größere Zellen in der kleinen Vorschau
        f.update(0.0, PREVIEW_SIZE, kind);
        for _ in 0..30 { f.update(0.1, PREVIEW_SIZE, kind); } // wie im Original ein Stück vorspulen
        f
    }

    fn spawn(w: f32, h: f32, anywhere: bool) -> Star {
        Star {
            x: rnd(0.0, w.max(1.0)), y: if anywhere { rnd(0.0, h.max(1.0)) } else { h + 20.0 },
            s: (rnd(1.6, 5.0)).round() * 2.0, v: rnd(3.0, 9.0), a: rnd(0.15, 0.6), ph: rnd(0.0, 6.28),
            hi: rand::thread_rng().gen_bool(0.2),
        }
    }

    /// `kind` = aktiver Hintergrund: nur dessen Zustand wird weitergerechnet (spart CPU).
    pub fn update(&mut self, dt: f32, size: (f32, f32), kind: &str) {
        self.t += dt;
        let (w, h) = size;
        if (w - self.size.0).abs() > 0.5 || (h - self.size.1).abs() > 0.5 {
            let (ow, oh) = self.size;
            if ow > 0.0 && oh > 0.0 { for p in &mut self.stars { p.x *= w / ow; p.y *= h / oh; } }
            self.size = size;
            let n = ((w * h / 9000.0).min(170.0)).round() as usize;
            while self.stars.len() < n { self.stars.push(Self::spawn(w, h, true)); }
            self.stars.truncate(n);
            self.rows = (h / self.cell).ceil() as usize + 1;
            let n = (w / self.cell).ceil() as usize;
            let rows = self.rows;
            self.cols = (0..n).map(|_| { let mut c = Col { speed: 0.0, len: 0, y: 0.0, delay: 0.0, lv: vec![], glyph: vec![0; rows + 4] }; shuffle(&mut c); new_col(&mut c, true, rows); c }).collect();
        }
        if kind == "stars" {
            for p in &mut self.stars {
                p.y -= p.v * dt;
                if p.y < -p.s { *p = Self::spawn(w, h, false); }
            }
        }
        if kind == "matrix" {
            let rows = self.rows;
            for c in &mut self.cols {
                if c.delay > 0.0 { c.delay -= dt; continue; }
                c.y += c.speed * dt;
                if c.y - c.len as f32 > rows as f32 { new_col(c, false, rows); }
            }
            // alle Zeichen wechseln schnell und zufällig (wie §k in Minecraft)
            self.acc += dt;
            if self.acc >= SWAP_EVERY {
                self.acc %= SWAP_EVERY;
                for c in &mut self.cols { shuffle(c); }
            }
        }
    }

    /// Zeichen-Atlas: jedes Zeichen einmal gesetzt (weiß), später nur eingefärbt gezeichnet.
    fn atlas(&self, painter: &Painter) -> Vec<Arc<Galley>> {
        let mut a = self.atlas.borrow_mut();
        if a.is_none() {
            let font = display((self.cell - 3.0).max(6.0));
            *a = Some(GLYPHS.chars().map(|g| painter.layout_no_wrap(g.to_string(), font.clone(), Color32::WHITE)).collect());
        }
        a.clone().unwrap()
    }

    /// Radialer Lichtschein: Mitte A, bei 50 % A*0,4, außen 0 (wie createRadialGradient).
    fn glow(painter: &Painter, c: Pos2, r: f32, rgb: [u8; 3], a: f32) {
        const N: usize = 48;
        let mut m = Mesh::default();
        m.colored_vertex(c, rgba(rgb, a));
        for k in 0..2 {
            let (rr, aa) = if k == 0 { (r * 0.5, a * 0.4) } else { (r, 0.0) };
            for i in 0..N {
                let ang = i as f32 / N as f32 * std::f32::consts::TAU;
                m.colored_vertex(c + vec2(ang.cos(), ang.sin()) * rr, rgba(rgb, aa));
            }
        }
        let n = N as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            m.add_triangle(0, 1 + i, 1 + j);
            let (a0, a1, b0, b1) = (1 + i, 1 + j, 1 + n + i, 1 + n + j);
            m.add_triangle(a0, a1, b0);
            m.add_triangle(a1, b1, b0);
        }
        painter.add(Shape::mesh(m));
    }

    pub fn draw(&self, painter: &Painter, rect: Rect, pal: &Palette, kind: &str, rounding: Rounding) {
        let p = painter.with_clip_rect(rect);
        let (vw, vh) = if self.size.0 > 0.0 { self.size } else { (rect.width(), rect.height()) };
        let k = rect.width() / vw; // Skalierung virtuell -> echt
        let at = |x: f32, y: f32| rect.min + vec2(x, y) * k;
        let (w, h) = (rect.width(), rect.height());
        match kind {
            "stars" => {
                if k >= 0.99 && w >= 400.0 {
                    self.draw_glow_bg(&p, rect, pal.fx_bg, Some((0.5, 0.44, pal.fx_rgb, pal.glow_a)), 1);
                } else {
                    p.rect_filled(rect, rounding, pal.fx_bg);
                    let r = vw.max(vh) * (0.42 + (self.t * 1.4).sin() * 0.03) * k;
                    Self::glow(&p, at(vw / 2.0, vh * 0.44), r, pal.fx_rgb, pal.glow_a);
                }
                for s in &self.stars {
                    let tw = 0.6 + 0.4 * (self.t * 3.0 + s.ph).sin();
                    let col = rgba(if s.hi { pal.fx_hi } else { pal.fx_rgb }, s.a * tw);
                    let x = s.x + (self.t * 0.8 + s.ph).sin() * 8.0;
                    let size = (s.s * k).max(1.0);
                    p.rect_filled(Rect::from_min_size(at(x, s.y), vec2(size, size)), 0.0, col);
                }
            }
            "matrix" => {
                // Hintergrund: Verlauf von links oben (bg2) nach rechts unten (bg)
                let mix = |a: Color32, b: Color32| Color32::from_rgb(((a.r() as u16 + b.r() as u16) / 2) as u8, ((a.g() as u16 + b.g() as u16) / 2) as u8, ((a.b() as u16 + b.b() as u16) / 2) as u8);
                let mut m = Mesh::default();
                m.colored_vertex(rect.left_top(), pal.fx_bg2);
                m.colored_vertex(rect.right_top(), mix(pal.fx_bg, pal.fx_bg2));
                m.colored_vertex(rect.right_bottom(), pal.fx_bg);
                m.colored_vertex(rect.left_bottom(), mix(pal.fx_bg, pal.fx_bg2));
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                p.add(Shape::mesh(m));
                let cell = self.cell * k;
                let ppp = painter.ctx().pixels_per_point();
                let glyphs = cell >= 7.0 && k >= 0.5;
                let atlas = if glyphs { self.atlas(&p) } else { vec![] };
                let color = |lv: i8| if lv >= LEVELS { rgba(pal.fx_hi, 0.95) } else { rgba(pal.fx_rgb, (lv as f32 + 1.0) / LEVELS as f32 * 0.5) };
                for (i, c) in self.cols.iter().enumerate() {
                    if c.delay > 0.0 || c.y < -(c.len as f32) { continue; }
                    let x = rect.min.x + i as f32 * cell;
                    for n in 0..c.len {
                        let lv = c.lv[n];
                        if lv < 0 { continue; }
                        let row_f = c.y - n as f32;
                        let row = row_f.floor();
                        if row < 0.0 || row as usize >= self.rows { continue; }
                        let y = rect.min.y + (row_f * cell * ppp).round() / ppp; // auf Bildschirmpixel runden
                        let col = color(lv);
                        if glyphs {
                            let g = &atlas[c.glyph[row as usize] as usize % atlas.len()];
                            let pos = Pos2::new(x + (cell - g.size().x) / 2.0, y + (cell - g.size().y) / 2.0 - 1.0);
                            let mut ts = TextShape::new(pos, g.clone(), col);
                            ts.override_text_color = Some(col);
                            p.add(Shape::Text(ts));
                        } else {
                            let s = (cell * 0.55).max(1.0);
                            p.rect_filled(Rect::from_min_size(Pos2::new(x + cell * 0.2, y + cell * 0.2), vec2(s, s)), 0.0, col);
                        }
                    }
                }
            }
            "grid" => {
                p.rect_filled(rect, rounding, pal.fx_bg);
                let c = rect.center();
                let stroke = |a: f32| Stroke::new(1.0_f32, rgba(pal.fx_rgb, a));
                for i in 0..24 {
                    let ang = i as f32 / 24.0 * std::f32::consts::TAU;
                    let d = vec2(ang.cos(), ang.sin()) * (w + h);
                    p.line_segment([c + d * 0.04, c + d], stroke(0.18));
                }
                for i in 0..10 {
                    let f = ((i as f32 + (self.t * 0.35) % 1.0) / 10.0).powf(2.2);
                    let half = vec2(w, h) * 0.5 * (0.04 + f * 1.6);
                    p.add(Shape::closed_line(
                        vec![c + vec2(-half.x, -half.y), c + vec2(half.x, -half.y), c + half, c + vec2(-half.x, half.y)],
                        stroke(0.08 + 0.35 * f.min(1.0)),
                    ));
                }
                Self::glow(&p, c, w.max(h) * 0.35, pal.fx_rgb, pal.glow_a * 0.8);
            }
            _ => {
                // Standard: ruhiger Verlauf
                p.rect_filled(rect, rounding, pal.bg);
                Self::glow(&p, rect.min + vec2(w * 0.5, h * 0.35), w.max(h) * 0.6, [pal.glow1.r(), pal.glow1.g(), pal.glow1.b()], 0.9);
            }
        }
    }

    pub fn animated(kind: &str) -> bool { kind != "default" }
}
