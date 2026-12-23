//! 3D-Spielerfigur (Port von src/skin3d.js). Statt WebGL zeichnet ein kleiner Software-Rasterizer mit Tiefenpuffer:
//! richtige Verdeckung (keine Sortierfehler), perspektivisch korrekte Textur, Kantenglättung durch Supersampling.
//! Das Ergebnis wird als Bild in egui gezeigt.
use crate::skinmesh::{self as M, Anim, Face};
use crate::wingmodel::{self as WM, Rig, WFace, WPart};
use crate::mctag::Tag;
use crate::wings::WingAsset;
use eframe::egui::{self, pos2, Color32, Context, Painter, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui};
use rand::Rng;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Pixel einer Textur (RGBA, nicht vormultipliziert)
#[derive(Clone)]
pub struct Img { pub w: usize, pub h: usize, pub px: Vec<u8> }

impl Img {
    pub fn decode(png: &[u8]) -> Option<Img> {
        let i = image::load_from_memory(png).ok()?.to_rgba8();
        Some(Img { w: i.width() as usize, h: i.height() as usize, px: i.into_raw() })
    }
}

pub struct SkinTex {
    /// eindeutige Kennung (ändert sich mit Skin/Cape): damit lassen sich fertige Bilder wiederverwenden
    id: u64,
    skin: Img,
    faces: Vec<Face>,
    cape: Option<Img>,
    /// Anzahl Bilder der Cape (Streifen untereinander) und das gerade gezeigte
    cape_frames: usize,
    cape_frame: std::cell::Cell<usize>,
    cape_faces: Vec<Face>,
    /// Wings (eigenes Modell + Textur, ggf. animiert); `hide_player` = nur die Wings zeigen (Karten)
    wings: Option<WingGear>,
    hide_player: bool,
    /// Namensschild über dem Kopf (wird von `Viewer::show_tag` pro Zeichnen gesetzt); dreht sich mit der Figur
    tag: RefCell<Option<Rc<Tag>>>,
    /// fertig gezeichnete Standbilder (Karten): (Breite, Höhe, ry, rx) -> Bild
    cache: RefCell<HashMap<(u32, u32, i32, i32), TextureHandle>>,
}

/// Wings an der Figur: Textur (Streifen, Bilder untereinander), Flächen des Modells und bei Bedrock-Modellen das Knochengerüst
pub struct WingGear {
    img: Img,
    frames: usize,
    frame: std::cell::Cell<usize>,
    /// Anzeigedauer pro Bild (ms); änderbar, damit der Regler im Dialog sofort wirkt
    ms: std::cell::Cell<u32>,
    faces: Vec<WFace>,
    rig: Option<Rig>,
    /// (R, Y): größter Abstand von der Drehachse (mit Reserve fürs Flattern) und größte Höhe, für den Kameraabstand
    extent: (f32, f32),
}

impl WingGear {
    fn new(a: &WingAsset) -> Option<WingGear> {
        let img = Img::decode(&a.tex)?;
        let faces = WM::build_faces(&a.model);
        if faces.is_empty() { return None; }
        let frames = (a.entry.frames.max(1) as usize).min(img.h.max(1));
        let extent = WM::extent(&faces);
        Some(WingGear { img, frames, frame: std::cell::Cell::new(0), ms: std::cell::Cell::new(a.entry.frame_ms), rig: Rig::new(&a.model, a.anim.as_ref()), faces, extent })
    }
}

pub(crate) fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl SkinTex {
    /// `ctx` wird nicht mehr gebraucht (Bild wird pro Zeichnen erzeugt), bleibt der Einfachheit halber im Aufruf.
    pub fn new(_ctx: &Context, _name: &str, png: &[u8], model: &str) -> Option<Self> {
        let skin = Img::decode(png)?;
        if skin.w < 64 || (skin.h != skin.w && skin.h != skin.w / 2) { return None; }
        let legacy = skin.h == skin.w / 2;
        Some(Self { id: next_id(), faces: M::build_faces(model == "slim", legacy), skin, cape: None, cape_frames: 1, cape_frame: std::cell::Cell::new(0), cape_faces: M::cape_faces(), wings: None, hide_player: false, tag: RefCell::new(None), cache: RefCell::new(HashMap::new()) })
    }

    /// Namensschild setzen oder entfernen
    pub fn set_tag(&self, t: Option<Rc<Tag>>) { *self.tag.borrow_mut() = t; }

    /// Dieselbe Figur mit Cape (PNG der Cape-Textur)
    pub fn with_cape(mut self, cape_png: Option<&[u8]>) -> Self {
        self.cape = cape_png.and_then(Img::decode);
        self.cape_frames = 1;
        self.id = next_id();
        self
    }

    /// Cape als Streifen mit `frames` Bildern untereinander (animierte Capes)
    pub fn with_cape_strip(mut self, cape_png: Option<&[u8]>, frames: u32) -> Self {
        self.cape = cape_png.and_then(Img::decode);
        self.cape_frames = frames.max(1) as usize;
        self.id = next_id();
        self
    }

    /// Welches Bild der Cape gezeigt wird (0 …)
    pub fn set_cape_frame(&self, f: usize) { self.cape_frame.set(f % self.cape_frames.max(1)); }
    pub fn cape_animated(&self) -> bool { self.cape.is_some() && self.cape_frames > 1 }

    /// Dieselbe Figur mit Wings (`None` = ohne)
    pub fn with_wings(mut self, wings: Option<&WingAsset>) -> Self {
        self.wings = wings.and_then(WingGear::new);
        self.id = next_id();
        self
    }
    /// Nur die Wings zeigen (kein Spieler), z. B. für die Karten der Bibliothek
    pub fn wings_only(mut self) -> Self { self.hide_player = true; self.id = next_id(); self }
    pub fn wings_animated(&self) -> bool { self.wings.as_ref().map(|w| w.frames > 1).unwrap_or(false) }
    /// Welches Bild der Wings-Textur gezeigt wird (0 …)
    pub fn set_wing_frame(&self, f: usize) { if let Some(w) = &self.wings { w.frame.set(f % w.frames.max(1)); } }
    /// Anzeigedauer pro Bild ändern (Regler im Dialog)
    pub fn set_wing_ms(&self, ms: u32) { if let Some(w) = &self.wings { w.ms.set(ms.max(1)); } }
    pub fn wing_ms(&self) -> u32 { self.wings.as_ref().map(|w| w.ms.get()).unwrap_or(100) }

    /// Kameraabstand: der gewünschte Wert, bei breiten Flügeln so weit zurück, dass sie ganz ins Bild passen.
    /// `margin` = zusätzlicher Platz links und rechts neben `rect` (Punkte), in dem noch gezeichnet werden darf.
    pub fn fit_dist(&self, dist: f32, rect: Rect, margin: f32) -> f32 {
        let Some(w) = &self.wings else { return dist };
        let (r, y) = w.extent;
        let t = (M::FOV.to_radians() / 2.0).tan();
        let aspect = ((rect.width() + 2.0 * margin) / rect.height().max(1.0)).max(0.2);
        dist.max((r / (t * aspect) + 0.6 * r) * 1.05).max((y / t + r) * 1.02)
    }
}

// ---------- Rasterizer ----------
/// Ein waagrechter Streifen des Bildes, `y0` = erste Zeile (jeder Kern bekommt seinen eigenen Streifen)
struct Buf<'a> { w: usize, y0: usize, h: usize, color: &'a mut [[f32; 4]], depth: &'a mut [f32] }

// Puffer werden zwischen Bildern wiederverwendet (spart pro Bild das Anlegen/Nullen von mehreren MB)
thread_local! { static SCRATCH: RefCell<(Vec<[f32; 4]>, Vec<f32>)> = RefCell::new((Vec::new(), Vec::new())); }
/// Größere Puffer (Teilpixel) bleiben nicht im Speicher: 1 500 000 ≈ 30 MB
const SCRATCH_KEEP: usize = 1_500_000;
/// Höchstens so viele Kerne rechnen an einem Bild; kleine Bilder bleiben auf einem
const MAX_THREADS: usize = 4;
const PARALLEL_FROM: usize = 120_000;

fn threads_for(subpixels: usize) -> usize {
    static CORES: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    if subpixels < PARALLEL_FROM { return 1; }
    *CORES.get_or_init(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(MAX_THREADS))
}

#[derive(Clone, Copy)]
struct V { x: f32, y: f32, z: f32, iw: f32, uw: f32, vw: f32 }

#[derive(Clone, Copy, PartialEq)]
enum Mode { Opaque, Alpha }

fn tri<const OPAQUE: bool>(buf: &mut Buf, t: &Img, shade: f32, vmap: (f32, f32), a: V, b: V, c: V) {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1e-6 { return; }
    // Vorderseiten laufen am Bildschirm im Uhrzeigersinn (Fläche < 0); die Grundschicht zeigt nur Vorderseiten
    if OPAQUE && area > 0.0 { return; }
    let (minx, maxx) = (a.x.min(b.x).min(c.x).floor().max(0.0) as usize, (a.x.max(b.x).max(c.x).ceil() as isize).min(buf.w as isize - 1));
    let (miny, maxy) = (a.y.min(b.y).min(c.y).floor().max(buf.y0 as f32) as usize, (a.y.max(b.y).max(c.y).ceil() as isize).min((buf.y0 + buf.h) as isize - 1));
    if maxx < 0 || maxy < miny as isize { return; }
    let inv = 1.0 / area;
    let (tw, th) = (t.w as f32, t.h as f32);
    let k = shade / 255.0;
    let w = buf.w;
    // Die Gewichte l0/l1/l2 (und damit z, 1/w, u/w, v/w) sind in x linear: E(px) = e + d*px.
    // Pro Zeile: Start und Schrittweite ausrechnen, den überdeckten Bereich eingrenzen und dann nur noch addieren.
    let (db0, db1) = (b.y - c.y, c.y - a.y);
    let (dl0, dl1) = (db0 * inv, db1 * inv);
    let dl2 = -(dl0 + dl1);
    let step = |p0: f32, p1: f32, p2: f32| dl0 * p0 + dl1 * p1 + dl2 * p2;
    let (dz, diw, duw, dvw) = (step(a.z, b.z, c.z), step(a.iw, b.iw, c.iw), step(a.uw, b.uw, c.uw), step(a.vw, b.vw, c.vw));
    const EPS: f32 = 1e-4;
    for y in miny..=maxy as usize {
        let py = y as f32 + 0.5;
        let e0 = (b.x * (c.y - py) - (b.y - py) * c.x) * inv; // l0 bei px = 0
        let e1 = (c.x * (a.y - py) - (c.y - py) * a.x) * inv;
        let e2 = 1.0 - e0 - e1;
        let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut empty = false;
        for (e, d) in [(e0, dl0), (e1, dl1), (e2, dl2)] {
            if d.abs() < 1e-12 { if e < -EPS { empty = true; } }
            else if d > 0.0 { lo = lo.max((-EPS * 2.0 - e) / d); }
            else { hi = hi.min((-EPS * 2.0 - e) / d); }
        }
        if empty || lo > hi + 2.0 { continue; }
        // px = x + 0.5  ->  x = px - 0.5; je 2 Pixel Sicherheitsrand
        let xs = if lo.is_finite() { ((lo - 0.5).floor() - 2.0).max(minx as f32) as usize } else { minx };
        let xe = if hi.is_finite() { ((hi - 0.5).ceil() + 2.0).min(maxx as f32) as isize } else { maxx };
        if xe < xs as isize { continue; }
        let px0 = xs as f32 + 0.5;
        let (mut l0, mut l1) = (e0 + dl0 * px0, e1 + dl1 * px0);
        let mut l2 = 1.0 - l0 - l1;
        let mut z = l0 * a.z + l1 * b.z + l2 * c.z;
        let mut iw = l0 * a.iw + l1 * b.iw + l2 * c.iw;
        let mut uw = l0 * a.uw + l1 * b.uw + l2 * c.uw;
        let mut vw = l0 * a.vw + l1 * b.vw + l2 * c.vw;
        let row = (y - buf.y0) * w;
        let (drow, crow) = (&mut buf.depth[row + xs..=row + xe as usize], &mut buf.color[row + xs..=row + xe as usize]);
        for (dp, cp) in drow.iter_mut().zip(crow.iter_mut()) {
            'pix: {
                if l0 < -EPS || l1 < -EPS || l2 < -EPS { break 'pix; }
                if z >= *dp { break 'pix; }
                let r = 1.0 / iw;
                let u = (uw * r).clamp(0.0, 0.99999);
                let v = (vmap.1 + (vw * r).clamp(0.0, 0.99999) * vmap.0).clamp(0.0, 0.99999);
                let ti = ((v * th) as usize * t.w + (u * tw) as usize) * 4;
                let p = &t.px[ti..ti + 4];
                if OPAQUE {
                    *cp = [p[0] as f32 * k, p[1] as f32 * k, p[2] as f32 * k, 1.0];
                    *dp = z;
                } else {
                    let al = p[3] as f32 / 255.0;
                    if al < 0.01 { break 'pix; }
                    let (d, ia) = (*cp, 1.0 - al);
                    *cp = [p[0] as f32 * k * al + d[0] * ia, p[1] as f32 * k * al + d[1] * ia, p[2] as f32 * k * al + d[2] * ia, al + d[3] * ia];
                    *dp = z;
                }
            }
            l0 += dl0; l1 += dl1; l2 += dl2; z += dz; iw += diw; uw += duw; vw += dvw;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind { Skin, Cape, Wing, Tag }

struct Proj { pts: [Pos2; 4], v: [V; 4], z: f32, face: usize, kind: Kind, shade: f32 }

/// Rechnet alle Flächen in Bildschirmpunkte (Punkte im `rect`) um.
fn project_faces(sk: &SkinTex, rect: Rect, ry: f32, rx: f32, b: f32, a: &Anim, dist: f32) -> (Vec<Proj>, Option<Pos2>) {
    let vp = M::view_proj(ry, rx, rect.width() / rect.height(), dist);
    const PARTS: [&str; 7] = ["head", "body", "rarm", "larm", "rleg", "lleg", "cape"];
    let poses: Vec<(&str, M::M4)> = PARTS.iter().map(|id| (*id, M::pose(id, b, a))).collect();
    let pose_of = |id: &str| poses.iter().find(|p| p.0 == id).map(|p| p.1).unwrap_or_else(M::ident);
    let mut out = Vec::with_capacity(sk.faces.len() + 6);
    // Eine Fläche mit der Matrix `m` in Bildschirmpunkte umrechnen (Flächen hinter der Kamera entfallen)
    let mut push = |m: &M::M4, corners: &[[f32; 3]; 4], uvs: &[[f32; 2]; 4], shade: f32, kind: Kind, face: usize| {
        let mut pts = [Pos2::ZERO; 4];
        let mut v = [V { x: 0.0, y: 0.0, z: 0.0, iw: 0.0, uw: 0.0, vw: 0.0 }; 4];
        let mut zsum = 0.0;
        for k in 0..4 {
            let w = M::transform(m, corners[k]);
            let c = M::transform(&vp, [w[0], w[1], w[2]]);
            if c[3] <= 0.01 { return; }
            let (nx, ny, nz) = (c[0] / c[3], c[1] / c[3], c[2] / c[3]);
            pts[k] = pos2(rect.center().x + nx * rect.width() / 2.0, rect.center().y - ny * rect.height() / 2.0);
            let iw = 1.0 / c[3];
            v[k] = V { x: 0.0, y: 0.0, z: nz, iw, uw: uvs[k][0] * iw, vw: uvs[k][1] * iw };
            zsum += nz;
        }
        out.push(Proj { pts, v, z: zsum / 4.0, face, kind, shade });
    };
    if !sk.hide_player { for (fi, f) in sk.faces.iter().enumerate() { push(&pose_of(f.part), &f.corners, &f.uv, f.shade, Kind::Skin, fi); } }
    if sk.cape.is_some() { for (fi, f) in sk.cape_faces.iter().enumerate() { push(&pose_of(f.part), &f.corners, &f.uv, f.shade, Kind::Cape, fi); } }
    if let Some(wg) = &sk.wings {
        // Java-Modelle: linker/rechter Flügel schlagen, die Mitte bleibt am Rücken. Bedrock: Knochen aus dem Rig (mit Animationsdatei).
        let (pl, pr, pc) = (M::pose("wingL", b, a), M::pose("wingR", b, a), M::pose("wingC", b, a));
        let bones = wg.rig.as_ref().map(|r| r.matrices(&pc, a.wing_t));
        for (fi, f) in wg.faces.iter().enumerate() {
            let m = match f.part { WPart::Left => pl, WPart::Right => pr, WPart::Center => pc, WPart::Bone(i) => bones.as_ref().and_then(|m| m.get(i).copied()).unwrap_or(pc) };
            push(&m, &f.corners, &f.uv, f.shade, Kind::Wing, fi);
        }
    }
    // Namensschild: eine Fläche knapp über dem Kopf (folgt jeder Kopfbewegung), steht in der Welt wie die Figur und dreht
    // sich daher mit ihr. Beide Seiten sind lesbar (die Rückseite wird gespiegelt, damit der Text nie verkehrt herum steht).
    if let Some(t) = sk.tag.borrow().as_ref() {
        const GAP: f32 = 1.3; // Abstand zwischen Kopfoberkante und Schild
        let a = M::transform(&pose_of("head"), [0.0, 16.0, 0.0]);
        let (hw, y0) = (t.units.0 / 2.0, a[1] + GAP);
        let corners = [[a[0] - hw, y0 + t.units.1, a[2]], [a[0] + hw, y0 + t.units.1, a[2]], [a[0] + hw, y0, a[2]], [a[0] - hw, y0, a[2]]];
        let mut pts = [Pos2::ZERO; 4];
        let mut c4 = [[0.0f32; 4]; 4];
        let mut ok = true;
        for k in 0..4 {
            let c = M::transform(&vp, corners[k]);
            if c[3] <= 0.01 { ok = false; break; }
            c4[k] = c;
            pts[k] = pos2(rect.center().x + c[0] / c[3] * rect.width() / 2.0, rect.center().y - c[1] / c[3] * rect.height() / 2.0);
        }
        if ok {
            let area = (pts[3].x - pts[0].x) * (pts[2].y - pts[0].y) - (pts[3].y - pts[0].y) * (pts[2].x - pts[0].x);
            let uvs: [[f32; 2]; 4] = if area <= 0.0 { [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] } else { [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]] };
            let mut v = [V { x: 0.0, y: 0.0, z: 0.0, iw: 0.0, uw: 0.0, vw: 0.0 }; 4];
            let mut zsum = 0.0;
            for k in 0..4 {
                let c = c4[k];
                let (nz, iw) = (c[2] / c[3], 1.0 / c[3]);
                v[k] = V { x: 0.0, y: 0.0, z: nz, iw, uw: uvs[k][0] * iw, vw: uvs[k][1] * iw };
                zsum += nz;
            }
            out.push(Proj { pts, v, z: zsum / 4.0, face: 0, kind: Kind::Tag, shade: 1.0 });
        }
    }
    let head = {
        let w = M::transform(&pose_of("head"), [0.0, 16.0, 0.0]);
        let c = M::transform(&vp, [w[0], w[1], w[2]]);
        if c[3] > 0.01 { Some(pos2(rect.center().x + c[0] / c[3] * rect.width() / 2.0, rect.center().y - c[1] / c[3] * rect.height() / 2.0)) } else { None }
    };
    (out, head)
}

/// Hat die Fläche überhaupt sichtbare Texel? (gleiche Schwelle wie beim Zeichnen: Alpha < 0,01 wird übersprungen)
fn face_has_alpha(img: &Img, f: &Face) -> bool {
    let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for uv in f.uv { u0 = u0.min(uv[0]); u1 = u1.max(uv[0]); v0 = v0.min(uv[1]); v1 = v1.max(uv[1]); }
    let cl = |v: f32, n: usize| ((v.clamp(0.0, 0.99999) * n as f32) as usize).min(n - 1);
    let (x0, x1, y0, y1) = (cl(u0, img.w), cl(u1, img.w), cl(v0, img.h), cl(v1, img.h));
    for y in y0..=y1 { for x in x0..=x1 { if img.px[(y * img.w + x) * 4 + 3] as f32 / 255.0 >= 0.01 { return true; } } }
    false
}

/// Zeichnet in einen Puffer von `size_px` (physische Pixel) mit Supersampling `ss`. `origin` = Punkt (oben links) im Raum der Projektion.
fn render(sk: &SkinTex, projs: &[Proj], origin: Pos2, ppp: f32, size_px: (usize, usize), ss: usize) -> egui::ColorImage {
    render_with(sk, projs, origin, ppp, size_px, ss, threads_for(size_px.0 * size_px.1 * ss * ss))
}

fn render_with(sk: &SkinTex, projs: &[Proj], origin: Pos2, ppp: f32, size_px: (usize, usize), ss: usize, threads: usize) -> egui::ColorImage {
    let (ow, oh) = size_px;
    let (w, h) = (ow * ss, oh * ss);
    let (mut color, mut depth) = SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut()));
    color.resize(w * h, [0.0; 4]);
    depth.resize(w * h, f32::INFINITY);
    // Cape-Bild vorab festhalten (`SkinTex` selbst darf nicht zwischen Threads geteilt werden)
    let (skin, cape, faces) = (&sk.skin, sk.cape.as_ref(), &sk.faces);
    let cape_vmap = (1.0 / sk.cape_frames as f32, sk.cape_frame.get() as f32 / sk.cape_frames as f32);
    let wing_img = sk.wings.as_ref().map(|w| &w.img);
    let tag_guard = sk.tag.borrow();
    let tag_img = tag_guard.as_ref().map(|t| &t.img);
    let wing_vmap = sk.wings.as_ref().map(|w| (1.0 / w.frames as f32, w.frame.get() as f32 / w.frames as f32)).unwrap_or((1.0, 0.0));
    let to_buf = |p: Pos2| ((p.x - origin.x) * ppp * ss as f32, (p.y - origin.y) * ppp * ss as f32);
    let draw = |buf: &mut Buf, pr: &Proj, mode: Mode| {
        let (img, vmap) = match pr.kind { Kind::Skin => (skin, (1.0, 0.0)), Kind::Cape => (cape.unwrap(), cape_vmap), Kind::Wing => (wing_img.unwrap(), wing_vmap), Kind::Tag => (tag_img.unwrap(), (1.0, 0.0)) };
        let mut v = pr.v;
        for k in 0..4 { let (x, y) = to_buf(pr.pts[k]); v[k].x = x; v[k].y = y; }
        // Ecken: 0=TL, 1=TR, 2=BR, 3=BL -> Dreiecke (TL,BL,BR) und (TL,BR,TR)
        let sh = pr.shade * 255.0;
        if mode == Mode::Opaque {
            tri::<true>(buf, img, sh, vmap, v[0], v[3], v[2]);
            tri::<true>(buf, img, sh, vmap, v[0], v[2], v[1]);
        } else {
            tri::<false>(buf, img, sh, vmap, v[0], v[3], v[2]);
            tri::<false>(buf, img, sh, vmap, v[0], v[2], v[1]);
        }
    };
    // Overlay-Flächen mit komplett durchsichtigem Textur-Bereich (leere Jacke/Ärmel/Hose) tragen nichts bei
    let mut alpha: Vec<&Proj> = projs.iter().filter(|p| p.kind != Kind::Skin || (faces[p.face].layer == 1 && face_has_alpha(skin, &faces[p.face]))).collect();
    alpha.sort_by(|a, b| b.z.partial_cmp(&a.z).unwrap_or(std::cmp::Ordering::Equal));

    let mut pixels = vec![Color32::TRANSPARENT; ow * oh];
    // Ein Streifen: leeren, zeichnen, herunterrechnen
    let band = |y0: usize, color: &mut [[f32; 4]], depth: &mut [f32], out: &mut [Color32]| {
        color.fill([0.0; 4]);
        depth.fill(f32::INFINITY);
        let mut b = Buf { w, y0: y0 * ss, h: out.len() / ow * ss, color, depth };
        let buf = &mut b;
        for pr in projs.iter().filter(|p| p.kind == Kind::Skin && faces[p.face].layer == 0) { draw(buf, pr, Mode::Opaque); }
        for &pr in &alpha { draw(buf, pr, Mode::Alpha); }

        // Herunterrechnen (Mittelwert, vormultipliziert), zeilenweise
        let n = (ss * ss) as f32;
        let mut acc = vec![[0.0f32; 4]; ow];
        for (y, line) in out.chunks_mut(ow).enumerate() {
            acc.iter_mut().for_each(|a| *a = [0.0; 4]);
            for dy in 0..ss {
                let row = &buf.color[(y * ss + dy) * w..(y * ss + dy) * w + w];
                for (a, px) in acc.iter_mut().zip(row.chunks_exact(ss)) {
                    for c in px { for k in 0..4 { a[k] += c[k]; } }
                }
            }
            for (dst, s) in line.iter_mut().zip(&acc) {
                let a = (s[3] / n * 255.0).round().clamp(0.0, 255.0) as u8;
                let f = |v: f32| ((v / n).round().clamp(0.0, 255.0) as u8).min(a);
                *dst = Color32::from_rgba_premultiplied(f(s[0]), f(s[1]), f(s[2]), a);
            }
        }
    };
    if ow > 0 && oh > 0 {
        let rows = oh.div_ceil(threads.max(1));
        let parts = color.chunks_mut(rows * ss * w).zip(depth.chunks_mut(rows * ss * w)).zip(pixels.chunks_mut(rows * ow)).enumerate();
        if threads <= 1 {
            for (i, ((c, d), o)) in parts { band(i * rows, c, d, o); }
        } else {
            std::thread::scope(|scope| {
                let band = &band;
                for (i, ((c, d), o)) in parts { scope.spawn(move || band(i * rows, c, d, o)); }
            });
        }
    }
    if color.capacity() <= SCRATCH_KEEP { SCRATCH.with(|s| *s.borrow_mut() = (color, depth)); }
    egui::ColorImage { size: [ow, oh], pixels }
}

/// Fläche, die die Figur belegt (Bildschirmpunkte), leicht vergrößert
fn bounds(projs: &[Proj], clip: Rect) -> Option<Rect> {
    let mut r: Option<Rect> = None;
    for p in projs { for q in p.pts { r = Some(match r { Some(r) => r.union(Rect::from_min_max(q, q)), None => Rect::from_min_max(q, q) }); } }
    r.map(|r| r.expand(2.0).intersect(clip)).filter(|r| r.width() > 1.0 && r.height() > 1.0)
}

/// Supersampling-Stufe der Live-Figur (2 = 2x2 Teilpixel pro Bildschirmpixel = glatte Kanten).
/// Ab dieser Bildschirmdichte (Punkte-Skalierung) wird nur noch 1 Teilpixel gerechnet: ca. 4x schneller, aber Treppenkanten.
/// Standard: aus (Wert unerreichbar hoch). Wer bei 200 %-Skalierung lieber CPU spart: z. B. auf 2.0 setzen.
fn ss_for(ppp: f32) -> usize { if ppp >= SS1_FROM_PPP { 1 } else { 2 } }
const SS1_FROM_PPP: f32 = 99.0;

/// Platz für ein Live-Bild (wird pro Zeichnen aktualisiert)
#[derive(Default)]
pub struct Canvas { tex: Option<TextureHandle>, key: u64, tag_rect: Option<Rect> }

/// Fingerabdruck von allem, was das fertige Bild beeinflusst. Gleicher Wert = gleiches Bild, kein neues Rendern nötig.
fn frame_key(sk: &SkinTex, projs: &[Proj], min: Pos2, size: (usize, usize), ppp: f32, ss: usize) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |v: u32| { h ^= v as u64; h = h.wrapping_mul(0x100000001b3); h ^= h >> 29; };
    mix(sk.id as u32); mix((sk.id >> 32) as u32); mix(sk.cape_frame.get() as u32); mix(sk.wings.as_ref().map(|w| w.frame.get() as u32).unwrap_or(0)); mix(ss as u32);
    if let Some(t) = sk.tag.borrow().as_ref() { mix(t.id as u32); mix((t.id >> 32) as u32); }
    mix(ppp.to_bits()); mix(min.x.to_bits()); mix(min.y.to_bits()); mix(size.0 as u32); mix(size.1 as u32);
    for p in projs {
        mix(p.face as u32); mix(p.kind as u32);
        for k in 0..4 { mix(p.pts[k].x.to_bits()); mix(p.pts[k].y.to_bits()); mix(p.v[k].z.to_bits()); mix(p.v[k].iw.to_bits()); }
    }
    h
}

/// Zeichnet die Figur in `rect`. Gibt die Bildschirmposition über dem Kopf zurück (für das Namensschild).
pub fn draw_figure(painter: &Painter, rect: Rect, sk: &SkinTex, ry: f32, rx: f32, b: f32, a: &Anim, dist: f32, canvas: &mut Canvas) -> Option<Pos2> {
    if rect.width() < 4.0 || rect.height() < 4.0 { return None; }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    let (projs, head) = project_faces(sk, rect, ry, rx, b, a, dist);
    // Bildschirmfläche des Namensschilds (zum Anklicken)
    canvas.tag_rect = projs.iter().find(|p| p.kind == Kind::Tag).map(|p| p.pts.iter().fold(Rect::NOTHING, |r, q| r.union(Rect::from_min_max(*q, *q))));
    let clip = rect.expand(rect.width().max(rect.height()) * 0.5);
    if let Some(bb) = bounds(&projs, clip) {
        // auf ganze Bildschirmpixel runden, damit das Bild scharf bleibt
        let min = pos2((bb.min.x * ppp).floor() / ppp, (bb.min.y * ppp).floor() / ppp);
        let size = ((((bb.max.x - min.x) * ppp).ceil()) as usize, (((bb.max.y - min.y) * ppp).ceil()) as usize);
        // Nur neu rendern + hochladen, wenn sich das Bild wirklich geändert hat (Ruhezustand = praktisch kein Aufwand)
        let ss = ss_for(ppp);
        let key = frame_key(sk, &projs, min, size, ppp, ss);
        if canvas.tex.is_none() || canvas.key != key {
            let img = render(sk, &projs, min, ppp, size, ss);
            match &mut canvas.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => canvas.tex = Some(ctx.load_texture("skin-live", img, TextureOptions::LINEAR)),
            }
            canvas.key = key;
        }
        if let Some(t) = &canvas.tex {
            let r = Rect::from_min_size(min, egui::vec2(size.0 as f32 / ppp, size.1 as f32 / ppp));
            painter.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
    head
}

/// Standbild (Karten in der Bibliothek): wird einmal gezeichnet und wiederverwendet.
pub fn draw_static(painter: &Painter, rect: Rect, sk: &SkinTex, ry: f32, rx: f32) {
    if rect.width() < 8.0 || rect.height() < 8.0 { return; }
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point();
    // Größe in 16-Pixel-Stufen, damit beim Ändern der Fenstergröße nicht ständig neu gezeichnet wird
    let q = |v: f32| (((v * ppp) / 16.0).ceil().max(1.0) * 16.0) as u32;
    let key = (q(rect.width()), q(rect.height()), ry.round() as i32, rx.round() as i32);
    let mut cache = sk.cache.borrow_mut();
    if cache.len() > 4 { cache.clear(); }
    let tex = cache.entry(key).or_insert_with(|| {
        let (w, h) = (key.0 as usize, key.1 as usize);
        let virt = Rect::from_min_size(Pos2::ZERO, egui::vec2(w as f32, h as f32));
        let (projs, _) = project_faces(sk, virt, ry, rx, 0.0, &Anim::default(), M::CAM_DIST_TIGHT);
        ctx.load_texture("skin-static", render(sk, &projs, Pos2::ZERO, 1.0, (w, h), 3), TextureOptions::LINEAR)
    });
    painter.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// Einzelbild ohne egui-Zeichenfläche (Karten der Wings-Bibliothek): Figur/Wings von hinten (`ry`) in `size` Pixeln, Kamera so,
/// dass auch breite Flügel ganz ins Bild passen. `flap` = Flügelschlag (0 = eng am Körper, 0,35 = Ruhestellung), Animationszeit 0.
pub fn snapshot(sk: &SkinTex, size: (usize, usize), ry: f32, rx: f32, dist: f32, flap: f32, ss: usize) -> egui::ColorImage {
    let virt = Rect::from_min_size(Pos2::ZERO, egui::vec2(size.0 as f32, size.1 as f32));
    let dist = sk.fit_dist(dist, virt, 0.0);
    let (projs, _) = project_faces(sk, virt, ry, rx, 0.0, &Anim { flap, ..Default::default() }, dist);
    render(sk, &projs, Pos2::ZERO, 1.0, size, ss)
}

/// Drehbare, bewegte Vorschau: Ziehen dreht die Figur, dazwischen atmet sie und spielt zufällig eine Animation.
pub struct Viewer { pub ry: f32, pub rx: f32, pub target: Option<f32>, pub neutral: bool, pub fixed_size: bool, pub no_zoom: bool, t0: Option<f64>, cur: Option<(&'static str, f32)>, last: Option<&'static str>, next_at: f32, canvas: Canvas }

impl Viewer {
    pub fn new(ry: f32, rx: f32) -> Self {
        Self { ry, rx, target: None, neutral: false, fixed_size: false, no_zoom: false, t0: None, cur: None, last: None, next_at: rand::thread_rng().gen_range(2.5..4.0), canvas: Canvas::default() }
    }

    /// Wo das Namensschild beim letzten Zeichnen auf dem Bildschirm lag
    pub fn tag_rect(&self) -> Option<Rect> { self.canvas.tag_rect }

    /// Wie `show`, mit Namensschild über dem Kopf, das sich mit der Figur dreht
    pub fn show_tag(&mut self, ui: &mut Ui, id: egui::Id, rect: Rect, sk: &SkinTex, animate: bool, dist: f32, tag: Option<Rc<Tag>>) -> Option<Pos2> {
        sk.set_tag(tag);
        let r = self.show(ui, id, rect, sk, animate, dist);
        sk.set_tag(None);
        r
    }

    pub fn show(&mut self, ui: &mut Ui, id: egui::Id, rect: Rect, sk: &SkinTex, animate: bool, dist: f32) -> Option<Pos2> {
        let now = crate::ui::anim_time(ui.ctx());
        let sec = (now - *self.t0.get_or_insert(now)) as f32;
        let resp = ui.interact(rect, id, Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
        if resp.dragged() {
            let d = resp.drag_delta();
            self.ry += d.x * 0.7;
            self.rx = (self.rx + d.y * 0.4).clamp(-30.0, 40.0);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if let Some(t) = self.target {
            self.ry += (t - self.ry) * 0.18;
            if (t - self.ry).abs() < 0.4 { self.ry = t; self.target = None; }
            ui.ctx().request_repaint();
        }
        let mut anim = if self.neutral { Anim::default() } else { M::pose_cool() };
        let mut b = 0.0;
        if animate {
            // Zwischendurch spielt zufällig eine Animation, nie dieselbe zweimal hintereinander
            if self.cur.is_none() && sec >= self.next_at {
                let names: Vec<&'static str> = M::ANIM_NAMES.iter().copied().filter(|n| Some(*n) != self.last).collect();
                let n = names[rand::thread_rng().gen_range(0..names.len())];
                self.last = Some(n);
                self.cur = Some((n, sec));
            }
            anim = Anim::default();
            if let Some((n, start)) = self.cur {
                let tt = sec - start;
                if tt >= M::anim_duration(n) { self.cur = None; self.next_at = sec + rand::thread_rng().gen_range(6.0..12.0); }
                else { anim = M::anim(n, tt); }
            }
            // Atmung in feinen Stufen, damit sie gleitet statt zu springen (gleiche Stufe = kein neues Rendern)
            b = (M::breath(sec) * 256.0).round() / 256.0;
            let busy = self.cur.is_some() || resp.dragged() || self.target.is_some();
            crate::ui::anim_repaint(ui.ctx(), std::time::Duration::from_millis(if busy { 16 } else { 33 }));
        }
        // Wings: Flügelschlag (nur bei eingeschalteter Animation, sonst Ruhestellung) und Zeit für Animationsdateien
        anim.flap = if animate { M::wing_flap(sec) } else { M::WING_REST };
        anim.wing_t = if animate { sec } else { 0.0 };
        // animierte Wings-Textur: Bild aus der Uhrzeit, Neuzeichnen im Takt der Bilder
        if sk.wings_animated() {
            let ms = sk.wing_ms().max(1) as f64;
            let t = now * 1000.0;
            sk.set_wing_frame((t / ms) as usize);
            crate::ui::anim_repaint(ui.ctx(), std::time::Duration::from_secs_f64(((ms - t % ms) / 1000.0).max(0.004)));
        }
        // Breite Flügel: Kamera rückt zurück, damit sie nicht abgeschnitten werden (neben dem Rahmen ist 60 Punkte Platz)
        // Cosmetics: Figur etwas kleiner und immer gleich groß, dafür eine Zeichenfläche innerhalb des Kastens
        let (dist, painter) = if self.fixed_size {
            let area = Rect::from_min_max(pos2(rect.left() + 2.0, rect.top() - 6.0), pos2(rect.right() - 2.0, rect.bottom()));
            (dist * 1.1, ui.ctx().layer_painter(ui.layer_id()).with_clip_rect(area))
        } else if self.no_zoom {
            // Startseite: bei großen Wings nicht herauszoomen
            (dist, ui.painter().with_clip_rect(rect.expand(160.0)))
        } else {
            (sk.fit_dist(dist, rect, 56.0), ui.painter().with_clip_rect(rect.expand(60.0)))
        };
        draw_figure(&painter, rect, sk, self.ry, self.rx, b, &anim, dist, &mut self.canvas)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> Img { Img { w, h, px: (0..w * h).flat_map(|_| c).collect() } }

    #[test]
    fn depth_buffer_hides_far_faces() {
        // zwei Quadrate hintereinander: das nähere muss gewinnen, egal in welcher Reihenfolge gezeichnet wird
        let (mut color, mut depth) = (vec![[0.0; 4]; 64], vec![f32::INFINITY; 64]);
        let mut buf = Buf { w: 8, y0: 0, h: 8, color: &mut color, depth: &mut depth };
        let red = solid(2, 2, [255, 0, 0, 255]);
        let blue = solid(2, 2, [0, 0, 255, 255]);
        let q = |z: f32| [V { x: 0.0, y: 0.0, z, iw: 1.0, uw: 0.0, vw: 0.0 }, V { x: 0.0, y: 8.0, z, iw: 1.0, uw: 0.0, vw: 1.0 }, V { x: 8.0, y: 8.0, z, iw: 1.0, uw: 1.0, vw: 1.0 }, V { x: 8.0, y: 0.0, z, iw: 1.0, uw: 1.0, vw: 0.0 }];
        let (near, far) = (q(0.2), q(0.8));
        for (img, v) in [(&red, &near), (&blue, &far)] { tri::<true>(&mut buf, img, 255.0, (1.0, 0.0), v[0], v[1], v[2]); tri::<true>(&mut buf, img, 255.0, (1.0, 0.0), v[0], v[2], v[3]); }
        assert_eq!(buf.color[4 * 8 + 4], [255.0, 0.0, 0.0, 1.0]); // rot (nah) vorne, obwohl blau (fern) später gezeichnet wurde
    }

    /// Zum Ansehen: schreibt Einzelbilder der Animationen nach /tmp/frames (cargo test dump_frames -- --ignored)
    #[test]
    #[ignore]
    fn dump_frames() {
        let png = std::fs::read(std::env::var("SKIN_PNG").unwrap_or("/tmp/test-skin.png".into())).unwrap();
        let cape = std::fs::read("/tmp/test-cape.png").ok();
        let sk = SkinTex::new(&Context::default(), "t", &png, "classic").unwrap().with_cape(cape.as_deref());
        std::fs::create_dir_all("/tmp/frames").unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(330.0, 440.0));
        let shots: [(&str, Anim, f32, f32); 7] = [
            ("look1", M::anim("look", 2.0), -28.0, 12.0), ("look2", M::anim("look", 5.0), -28.0, 12.0),
            ("wave", M::anim("wave", 1.6), -28.0, 12.0), ("cheer", M::anim("cheer", 1.4), -28.0, 12.0),
            ("walk", M::anim("walk", 1.2), -28.0, 12.0), ("back", Anim::default(), 160.0, 12.0), ("side", M::pose_cool(), 80.0, 12.0)];
        let mut sheet = image::RgbaImage::from_pixel(330 * 7, 440, image::Rgba([20, 26, 40, 255]));
        for (i, (_, a, ry, rx)) in shots.iter().enumerate() {
            let (p, _) = project_faces(&sk, rect, *ry, *rx, 0.5, a, M::CAM_DIST);
            let img = render(&sk, &p, Pos2::ZERO, 1.0, (330, 440), 2);
            for (j, c) in img.pixels.iter().enumerate() {
                let (x, y) = ((j % 330) as u32, (j / 330) as u32);
                let a = c.a() as f32 / 255.0;
                let dst = sheet.get_pixel_mut(x + 330 * i as u32, y);
                for k in 0..3 { dst[k] = (c[k] as f32 + dst[k] as f32 * (1.0 - a)).min(255.0) as u8; }
            }
        }
        sheet.save("/tmp/frames/sheet.png").unwrap();
    }

    /// Zum Ansehen: Figur mit Wings von hinten/seitlich nach /tmp/frames/wings.png (WING_DIR=Ordner mit <name>.json/.png)
    /// cargo test dump_wings -- --ignored
    #[test]
    #[ignore]
    fn dump_wings() {
        use crate::wings::{WingAsset, WingEntry};
        let dir = std::env::var("WING_DIR").unwrap_or("/tmp/wing-samples".into());
        let names: Vec<String> = std::env::var("WING_NAMES").unwrap_or("engel,blitz,nebel-lila".into()).split(',').map(String::from).collect();
        let mut px = vec![0u8; 64 * 64 * 4];
        for (i, p) in px.chunks_mut(4).enumerate() { p.copy_from_slice(&[90 + (i % 64) as u8, 140, 200 - (i / 64) as u8, 255]); }
        let mut skin_png = vec![];
        image::RgbaImage::from_raw(64, 64, px).unwrap().write_to(&mut std::io::Cursor::new(&mut skin_png), image::ImageFormat::Png).unwrap();
        std::fs::create_dir_all("/tmp/frames").unwrap();
        let (cw, ch) = (300u32, 400u32);
        let mut sheet = image::RgbaImage::from_pixel(cw * 4, ch * names.len() as u32, image::Rgba([20, 26, 40, 255]));
        for (row, n) in names.iter().enumerate() {
            let model = crate::wingmodel::parse_model(&std::fs::read_to_string(format!("{dir}/{n}.json")).unwrap()).unwrap();
            let tex = std::fs::read(format!("{dir}/{n}.png")).unwrap();
            let (w, h) = crate::wingmodel::image_size(&tex, "png").unwrap();
            let info = crate::wingmodel::texture_info(w, h, None).unwrap();
            let entry: WingEntry = serde_json::from_value(serde_json::json!({"id":"x","name":n,"model":"a/model.json","texture":"a/texture.png","width":info.width,"height":info.height,"frames":info.frames,"frameMs":90})).unwrap();
            let asset = WingAsset { entry, model, tex, anim: None };
            let sk = SkinTex::new(&Context::default(), "t", &skin_png, "classic").unwrap().with_wings(Some(&asset));
            sk.set_wing_frame(info.frames as usize / 2);
            let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(cw as f32, ch as f32));
            let views: [(f32, f32, f32); 4] = [(160.0, 8.0, 0.0), (160.0, 8.0, 1.0), (90.0, 8.0, 0.5), (20.0, 8.0, 0.5)];
            for (i, (ry, rx, flap)) in views.iter().enumerate() {
                let a = Anim { flap: *flap, ..Default::default() };
                let dist = sk.fit_dist(M::CAM_DIST, rect, 56.0);
                let (p, _) = project_faces(&sk, rect, *ry, *rx, 0.0, &a, dist);
                let img = render(&sk, &p, Pos2::ZERO, 1.0, (cw as usize, ch as usize), 2);
                for (j, c) in img.pixels.iter().enumerate() {
                    let (x, y) = ((j % cw as usize) as u32, (j / cw as usize) as u32);
                    let al = c.a() as f32 / 255.0;
                    let dst = sheet.get_pixel_mut(x + cw * i as u32, y + ch * row as u32);
                    for k in 0..3 { dst[k] = (c[k] as f32 + dst[k] as f32 * (1.0 - al)).min(255.0) as u8; }
                }
            }
        }
        sheet.save("/tmp/frames/wings.png").unwrap();
    }

    /// Zum Ansehen: Figur mit Namensschild aus mehreren Blickwinkeln nach /tmp/frames/tagscene.png
    /// cargo test dump_tag_scene -- --ignored
    #[test]
    #[ignore]
    fn dump_tag_scene() {
        let mut px = vec![0u8; 64 * 64 * 4];
        for (i, p) in px.chunks_mut(4).enumerate() { p.copy_from_slice(&[200 - (i / 64) as u8, 170, 120 + (i % 64) as u8, 255]); }
        let mut png = vec![];
        image::RgbaImage::from_raw(64, 64, px).unwrap().write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let sk = SkinTex::new(&Context::default(), "t", &png, "classic").unwrap();
        sk.set_tag(Some(Rc::new(Tag::new("Craft3rJan", true))));
        std::fs::create_dir_all("/tmp/frames").unwrap();
        let (cw, ch) = (380u32, 460u32);
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(cw as f32, ch as f32));
        let angles = [0.0f32, 35.0, 70.0, 90.0, 125.0, 180.0, -28.0];
        let mut sheet = image::RgbaImage::from_pixel(cw * angles.len() as u32, ch, image::Rgba([14, 20, 36, 255]));
        for (i, ry) in angles.iter().enumerate() {
            let (p, _) = project_faces(&sk, rect, *ry, 8.0, 0.0, &Anim::default(), M::CAM_DIST);
            let img = render(&sk, &p, Pos2::ZERO, 1.0, (cw as usize, ch as usize), 2);
            for (j, c) in img.pixels.iter().enumerate() {
                let (x, y) = ((j % cw as usize) as u32, (j / cw as usize) as u32);
                let a = c.a() as f32 / 255.0;
                let dst = sheet.get_pixel_mut(x + cw * i as u32, y);
                for k in 0..3 { dst[k] = (c[k] as f32 + dst[k] as f32 * (1.0 - a)).min(255.0) as u8; }
            }
        }
        sheet.save("/tmp/frames/tagscene.png").unwrap();
    }

    #[test]
    fn full_figure_renders_and_second_layer_is_double_sided() {
        let mut px = vec![0u8; 64 * 64 * 4];
        for p in px.chunks_mut(4) { p.copy_from_slice(&[200, 150, 120, 255]); }
        let sk = SkinTex { id: 0, skin: Img { w: 64, h: 64, px }, faces: M::build_faces(false, false), cape: None, cape_frames: 1, cape_frame: std::cell::Cell::new(0), cape_faces: M::cape_faces(), wings: None, hide_player: false, tag: RefCell::new(None), cache: RefCell::new(HashMap::new()) };
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 300.0));
        for ry in [0.0, 90.0, 180.0, -90.0] {
            let (p, _) = project_faces(&sk, rect, ry, 10.0, 0.0, &Anim::default(), M::CAM_DIST);
            let bb = bounds(&p, rect.expand(100.0)).unwrap();
            let img = render(&sk, &p, bb.min, 1.0, ((bb.width().ceil()) as usize, (bb.height().ceil()) as usize), 2);
            let filled = img.pixels.iter().filter(|c| c.a() > 200).count();
            assert!(filled > 2000, "ry={ry}: nur {filled} Pixel");
            // mehrere Kerne müssen exakt dasselbe Bild liefern wie einer
            let size = (img.size[0], img.size[1]);
            let one = render_with(&sk, &p, bb.min, 1.0, size, 2, 1);
            for n in [2, 3, 4] { assert!(render_with(&sk, &p, bb.min, 1.0, size, 2, n).pixels == one.pixels, "ry={ry}, {n} Threads"); }
        }
    }
}
