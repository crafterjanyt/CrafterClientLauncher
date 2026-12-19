//! Geometrie der Minecraft-Spielerfigur: Quader, UV-Zuordnung zur Skin-Textur, Matrizen und Animationen
//! (1:1 aus src/skinmesh.js). Spaltenweise 4×4-Matrizen wie in WebGL.
pub type M4 = [f32; 16];

pub fn ident() -> M4 { [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.] }

pub fn mul(a: &M4, b: &M4) -> M4 {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
        }
    }
    o
}
pub fn translate(x: f32, y: f32, z: f32) -> M4 { let mut m = ident(); m[12] = x; m[13] = y; m[14] = z; m }
pub fn scale(x: f32, y: f32, z: f32) -> M4 { let mut m = ident(); m[0] = x; m[5] = y; m[10] = z; m }
fn rad(d: f32) -> f32 { d.to_radians() }
pub fn rot_x(d: f32) -> M4 { let (s, c) = rad(d).sin_cos(); let mut m = ident(); m[5] = c; m[6] = s; m[9] = -s; m[10] = c; m }
pub fn rot_y(d: f32) -> M4 { let (s, c) = rad(d).sin_cos(); let mut m = ident(); m[0] = c; m[2] = -s; m[8] = s; m[10] = c; m }
pub fn rot_z(d: f32) -> M4 { let (s, c) = rad(d).sin_cos(); let mut m = ident(); m[0] = c; m[1] = s; m[4] = -s; m[5] = c; m }
pub fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (rad(fov_deg) / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect; m[5] = f; m[10] = (far + near) / (near - far); m[11] = -1.0; m[14] = (2.0 * far * near) / (near - far);
    m
}
/// Drehung um einen Drehpunkt
pub fn about(p: [f32; 3], m: &M4) -> M4 { mul(&translate(p[0], p[1], p[2]), &mul(m, &translate(-p[0], -p[1], -p[2]))) }

pub fn transform(m: &M4, p: [f32; 3]) -> [f32; 4] {
    let mut o = [0.0; 4];
    for r in 0..4 { o[r] = m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]; }
    o
}

pub const CAM_DIST: f32 = 84.0; // Live-Vorschau: Platz für erhobene Arme
pub const CAM_DIST_TIGHT: f32 = 72.0; // Standbilder in den Karten: Figur füllt das Bild
pub const FOV: f32 = 30.0;

/// Kamera: Figur um Y (ry) und X (rx) gedreht, Blick aus +Z auf den Ursprung.
pub fn view_proj(ry: f32, rx: f32, aspect: f32, dist: f32) -> M4 {
    mul(&perspective(FOV, aspect, 10.0, 250.0), &mul(&translate(0.0, 0.0, -dist), &mul(&rot_x(rx), &rot_y(ry))))
}

// ---------- Körperteile ----------
// y zeigt nach oben, +z ist vorne (Blickrichtung der Figur), +x ist rechts im Bild.
pub struct PartDef { pub id: &'static str, pub size: [f32; 3], pub c: [f32; 3], pub tx: f32, pub ty: f32, pub ov: Option<[f32; 3]>, pub mirror: bool }

pub fn parts(slim: bool, legacy: bool) -> Vec<PartDef> {
    let aw = if slim { 3.0 } else { 4.0 };
    let p = |id, size, c, tx, ty, ov, mirror| PartDef { id, size, c, tx, ty, ov, mirror };
    vec![
        p("head", [8., 8., 8.], [0., 12., 0.], 0., 0., Some([32., 0., 0.4]), false),
        p("body", [8., 12., 4.], [0., 2., 0.], 16., 16., Some([16., 32., 0.2]), false),
        p("rarm", [aw, 12., 4.], [-(4. + aw / 2.), 2., 0.], 40., 16., Some([40., 32., 0.2]), false),
        if legacy { p("larm", [aw, 12., 4.], [4. + aw / 2., 2., 0.], 40., 16., None, true) }
        else { p("larm", [aw, 12., 4.], [4. + aw / 2., 2., 0.], 32., 48., Some([48., 48., 0.2]), false) },
        p("rleg", [4., 12., 4.], [-2., -10., 0.], 0., 16., Some([0., 32., 0.2]), false),
        if legacy { p("lleg", [4., 12., 4.], [2., -10., 0.], 0., 16., None, true) }
        else { p("lleg", [4., 12., 4.], [2., -10., 0.], 16., 48., Some([0., 48., 0.2]), false) },
    ]
}

/// Eine Fläche: 4 Ecken (oben-links, oben-rechts, unten-rechts, unten-links von außen gesehen) und Textur-UVs.
#[derive(Clone)]
pub struct Face { pub part: &'static str, pub layer: u8, pub corners: [[f32; 3]; 4], pub uv: [[f32; 2]; 4], pub shade: f32 }

fn box_faces(p: &PartDef, tx: f32, ty: f32, g: f32, tex_w: f32, tex_h: f32, layer: u8, inset: f32, rot180: bool) -> Vec<Face> {
    let [w, h, d] = p.size;
    let [cx, cy, cz] = p.c;
    let (x0, x1) = (cx - w / 2. - g, cx + w / 2. + g);
    let (y0, y1) = (cy - h / 2. - g, cy + h / 2. + g);
    let (z0, z1) = (cz - d / 2. - g, cz + d / 2. + g);
    let (mut r_front, mut r_back) = ([tx + d, ty + d, w, h], [tx + 2. * d + w, ty + d, w, h]);
    let (mut r_right, mut r_left) = ([tx, ty + d, d, h], [tx + d + w, ty + d, d, h]);
    if rot180 { // Cape: Modell ist um 180° gedreht, vorne/hinten und links/rechts tauschen
        std::mem::swap(&mut r_front, &mut r_back);
        std::mem::swap(&mut r_right, &mut r_left);
    }
    let r_top = [tx + d, ty, w, d];
    let r_bottom = [tx + d + w, ty, w, d];
    let m = p.mirror;
    // (Ecken, Textur-Rechteck, Helligkeit, vertikal gedreht)
    let faces: [([[f32; 3]; 4], [f32; 4], f32, bool); 6] = [
        ([[x0, y1, z1], [x1, y1, z1], [x1, y0, z1], [x0, y0, z1]], r_front, 0.92, false),
        ([[x1, y1, z0], [x0, y1, z0], [x0, y0, z0], [x1, y0, z0]], r_back, 0.92, false),
        ([[x0, y1, z0], [x0, y1, z1], [x0, y0, z1], [x0, y0, z0]], if m { r_left } else { r_right }, 0.8, false),
        ([[x1, y1, z1], [x1, y1, z0], [x1, y0, z0], [x1, y0, z1]], if m { r_right } else { r_left }, 0.8, false),
        ([[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]], r_top, 1.0, false),
        ([[x0, y0, z1], [x1, y0, z1], [x1, y0, z0], [x0, y0, z0]], r_bottom, 0.6, true),
    ];
    faces.iter().map(|(corners, rc, shade, flip_v)| {
        let [ux, uy, uw, uh] = *rc;
        // Kanten leicht nach innen rücken, damit keine Nachbarpixel auf der Kante landen
        let (mut u0, mut u1) = (ux / tex_w + inset, (ux + uw) / tex_w - inset);
        let (v0, v1) = (uy / tex_h + inset, (uy + uh) / tex_h - inset);
        if m { std::mem::swap(&mut u0, &mut u1); } // gespiegelt (alte Skins: linke Gliedmaßen)
        let uv = if *flip_v { [[u0, v1], [u1, v1], [u1, v0], [u0, v0]] } else { [[u0, v0], [u1, v0], [u1, v1], [u0, v1]] };
        Face { part: p.id, layer, corners: *corners, uv, shade: *shade }
    }).collect()
}

/// Alle Flächen: erst die Grundschicht, dann die zweite Ebene (Hut, Jacke, Ärmel, Hose).
pub fn build_faces(slim: bool, legacy: bool) -> Vec<Face> {
    let (tex_w, tex_h, inset) = (64.0, if legacy { 32.0 } else { 64.0 }, 0.0019);
    let list = parts(slim, legacy);
    let mut out: Vec<Face> = list.iter().flat_map(|p| box_faces(p, p.tx, p.ty, 0.0, tex_w, tex_h, 0, inset, false)).collect();
    for p in list.iter().filter(|p| p.ov.is_some() && (!legacy || p.id == "head")) {
        let ov = p.ov.unwrap();
        out.extend(box_faces(p, ov[0], ov[1], ov[2], tex_w, tex_h, 1, inset, false));
    }
    out
}

/// Cape: 10×16×1 am Rücken. Textur-Ursprung (0,0), Layout 64×32 (HD ist nur eine größere Textur).
pub fn cape_faces() -> Vec<Face> {
    let p = PartDef { id: "cape", size: [10., 16., 1.], c: [0., 0., -3.], tx: 0., ty: 0., ov: None, mirror: false };
    box_faces(&p, 0.0, 0.0, 0.0, 64.0, 32.0, 1, 0.0019, true)
}

// ---------- Bewegung ----------
#[derive(Clone, Copy, Default, Debug)]
pub struct Anim {
    pub twist: f32, pub lean: f32, pub head_x: f32, pub head_y: f32, pub head_z: f32,
    pub r_lift: f32, pub r_yaw: f32, pub r_roll: f32, pub l_lift: f32, pub l_yaw: f32, pub l_roll: f32,
    // Beine: Lift = nach vorn (+) / hinten (−) schwingen, Spread = zur Seite spreizen. up = ganze Figur nach oben (Hüpfen).
    pub r_leg_lift: f32, pub l_leg_lift: f32, pub r_leg_spread: f32, pub l_leg_spread: f32, pub up: f32,
    // Wings: flap = Flügelschlag 0 (eng am Körper) … 1 (weit nach hinten offen), wing_t = Sekunden für Animationsdateien (q.life_time)
    pub flap: f32, pub wing_t: f32,
}

fn sm(x: f32) -> f32 { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) }
/// 0 -> 1 zwischen a und b, gehalten, 1 -> 0 zwischen c und d
fn win(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 { sm((t - a) / (b - a)) - sm((t - c) / (d - c)) }

const BREATH_PERIOD: f32 = 3.0;
/// Atmen: 0 (aus) … 1 (ein)
pub fn breath(t: f32) -> f32 { 0.5 - 0.5 * (2.0 * std::f32::consts::PI * t / BREATH_PERIOD).cos() }

pub const ANIM_NAMES: [&str; 4] = ["wave", "look", "cheer", "walk"];

pub fn anim_duration(name: &str) -> f32 { match name { "wave" => 3.8, "look" => 7.2, "cheer" => 3.6, _ => 4.2 } }

pub fn anim(name: &str, t: f32) -> Anim {
    let pi2 = 2.0 * std::f32::consts::PI;
    match name {
        // Winken (rechte Hand)
        "wave" => {
            let up = win(t, 0.0, 0.6, 3.1, 3.8);
            let wag = (pi2 * 2.4 * (t - 0.45).max(0.0)).sin();
            Anim { r_lift: 150.0 * up, r_roll: up * (26.0 + 12.0 * wag), head_z: 5.0 * up, head_x: -2.0 * up, lean: 1.5 * up, ..Default::default() }
        }
        // „erst die linke, dann die rechte Hand ansehen“
        "look" => {
            let l = win(t, 0.0, 1.0, 3.0, 3.9);
            let r = win(t, 3.0, 3.9, 6.0, 6.9);
            let lh = win(t, 0.0, 0.8, 3.2, 3.65);
            let rh = win(t, 3.2, 3.65, 6.1, 6.9);
            let turn = |t0: f32, k: f32| 4.0 * (pi2 * 0.7 * (t - t0).max(0.0)).sin() * k;
            Anim { l_lift: 42.0 * l, l_yaw: -14.0 * l, l_roll: turn(1.0, l), r_lift: 42.0 * r, r_yaw: 14.0 * r, r_roll: turn(3.9, r),
                head_y: 22.0 * (lh - rh), head_x: 17.0 * (lh + rh), twist: 4.0 * (lh - rh), ..Default::default() }
        }
        // Jubeln: beide Arme nach oben, die Figur hüpft im Takt
        "cheer" => {
            let up = win(t, 0.0, 0.5, 3.0, 3.5);
            let k = (t - 0.4).max(0.0);
            let wag = (pi2 * 3.0 * k).sin();
            let hop = up * (pi2 * 1.5 * k).sin().abs();
            Anim { r_lift: 165.0 * up, l_lift: 165.0 * up, r_roll: up * (22.0 + 7.0 * wag), l_roll: -up * (22.0 + 7.0 * wag),
                head_x: -9.0 * up, up: 2.2 * hop, r_leg_lift: -10.0 * hop, l_leg_lift: 14.0 * hop, r_leg_spread: 6.0 * up, l_leg_spread: 6.0 * up, ..Default::default() }
        }
        // Marschieren auf der Stelle
        _ => {
            let k = win(t, 0.0, 0.5, 3.7, 4.2);
            let ph = pi2 * 1.15 * t;
            let s = ph.sin() * k;
            Anim { r_lift: 40.0 * s, l_lift: -40.0 * s, r_leg_lift: -36.0 * s, l_leg_lift: 36.0 * s, twist: 5.0 * s, up: 0.7 * ph.cos().abs() * k, head_y: -4.0 * s, ..Default::default() }
        }
    }
}

/// Feste Pose für „Animation aus“: rechter Arm winkt hoch, leichter Schritt, Oberkörper dreht sich weg.
pub fn pose_cool() -> Anim {
    Anim { r_lift: 138.0, r_roll: 34.0, l_lift: 10.0, l_roll: -9.0, twist: -12.0, lean: 4.0, head_z: 7.0, head_x: -5.0, head_y: 10.0,
        r_leg_lift: -24.0, l_leg_lift: 20.0, r_leg_spread: 7.0, l_leg_spread: 5.0, ..Default::default() }
}

/// Matrix für ein Körperteil. b = Atmung, a = Animationswerte.
pub fn pose(id: &str, b: f32, a: &Anim) -> M4 {
    let m = pose0(id, b, a);
    if a.up != 0.0 { mul(&translate(0.0, a.up, 0.0), &m) } else { m }
}

fn pose0(id: &str, b: f32, a: &Anim) -> M4 {
    let (sx, sy, sz) = (1.0 + 0.025 * b, 1.0 + 0.025 * b, 1.0 + 0.14 * b);
    let lift = 12.0 * 0.025 * b; // Oberkante des Oberkörpers steigt um so viel
    let p = about([0., -4., 0.], &mul(&rot_z(a.lean), &rot_y(a.twist)));
    let arm = |sgn: f32, lift2: f32, yaw: f32, roll: f32| {
        mul(&p, &mul(&translate(sgn * 0.1 * b, lift, 0.0),
            &about([sgn * 5.0, 8.0, 0.0], &mul(&rot_z(roll + sgn * 3.5 * b), &mul(&rot_y(yaw), &rot_x(-lift2))))))
    };
    match id {
        "body" => mul(&p, &about([0., -4., 0.], &scale(sx, sy, sz))),
        "head" => mul(&p, &mul(&translate(0.0, lift, 0.0),
            &about([0., 8., 0.], &mul(&rot_y(a.head_y), &mul(&rot_x(a.head_x - 2.5 * b), &rot_z(a.head_z)))))),
        "rarm" => arm(-1.0, a.r_lift, a.r_yaw, a.r_roll),
        "larm" => arm(1.0, a.l_lift, a.l_yaw, a.l_roll),
        // Beine: Drehpunkt in der Hüfte, schwingen nach vorn/hinten und spreizen zur Seite
        "rleg" => about([-2., -4., 0.], &mul(&rot_z(-a.r_leg_spread), &rot_x(-a.r_leg_lift))),
        "lleg" => about([2., -4., 0.], &mul(&rot_z(a.l_leg_spread), &rot_x(-a.l_leg_lift))),
        // Cape: hängt leicht nach hinten, folgt dem Oberkörper (Atmung, Drehung)
        "cape" => mul(&p, &mul(&translate(0.0, lift, 0.0), &about([0., 8., -2.5], &rot_x(5.0 + 1.2 * b)))),
        // Wings: sitzen dicht am Rücken und folgen dem Oberkörper. Sie schlagen weich vor und zurück (Drehung um die Hochachse an der
        // Innenkante): a.flap = 0 (eng am Körper) … 1 (weit nach hinten offen).
        "wingC" => mul(&p, &translate(0.0, lift, 0.0)),
        "wingL" | "wingR" => {
            let sgn = if id == "wingL" { 1.0 } else { -1.0 }; // links = +x
            let ang = -5.5 + 39.5 * a.flap; // -5,5° (eng am Körper, die Flügel gehen kaum an den Armen vorbei) … +34° (nach hinten offen)
            mul(&p, &mul(&translate(0.0, lift, 0.0), &about([sgn * 4.5, 6.0, -2.4], &rot_y(sgn * ang))))
        }
        _ => ident(),
    }
}

/// Flügelschlag: gleichmäßig weich vor und zurück („wusch, wusch“), eine Welle alle 1,8 Sekunden. 0 = vorn (angelegt), 1 = ganz hinten.
/// Cosinus statt Sprungfunktion: Geschwindigkeit und Beschleunigung ändern sich stetig, es gibt keine Ecken in der Bewegung.
pub const WING_PERIOD: f32 = 1.8;
pub fn wing_flap(sec: f32) -> f32 { 0.5 - 0.5 * (2.0 * std::f32::consts::PI * sec / WING_PERIOD).cos() }
/// Ruhestellung der Flügel, wenn die Animation aus ist
pub const WING_REST: f32 = 0.35;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices_basic() {
        let m = mul(&translate(1.0, 2.0, 3.0), &rot_y(90.0));
        let p = transform(&m, [1.0, 0.0, 0.0]);
        // (1,0,0) um 90° um Y -> (0,0,-1), dann verschoben
        assert!((p[0] - 1.0).abs() < 1e-5 && (p[1] - 2.0).abs() < 1e-5 && (p[2] - 2.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn face_counts_and_uvs() {
        assert_eq!(build_faces(false, false).len(), 6 * (6 + 6)); // 6 Teile + 6 zweite Ebenen (Hut, Jacke, 2 Ärmel, 2 Hosenbeine)
        assert_eq!(build_faces(true, true).len(), 6 * (6 + 1)); // alte Skins: nur Hut
        for f in build_faces(false, false) {
            for uv in f.uv { assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]), "{:?}", f.uv); }
        }
    }

    #[test]
    fn neutral_pose_is_identity_without_breath() {
        for id in ["head", "body", "rarm", "larm", "rleg", "lleg"] {
            let m = pose(id, 0.0, &Anim::default());
            for (i, v) in ident().iter().enumerate() { assert!((m[i] - v).abs() < 1e-5, "{id} {i}"); }
        }
    }
}
