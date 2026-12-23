//! Wings-Modelle: Prüfung, Geometrie für die 3D-Vorschau, Bedrock-Rig mit Molang/Keyframe-Animation
//! (Port von src/wingmodel.js). Läuft im Launcher beim Hochladen (Prüfung) und im Software-Rasterizer (Zeichnen).
//!
//! Formate:
//!  * Java: Minecraft-Java-Modell (Blockbench „Java Block/Item“), nur `elements` zählen.
//!  * Bedrock/GeckoLib: `.geo.json` (z. B. Lunar-Client-Cosmetics): Knochen mit Pivot/Drehung und Würfel (Box-UV oder UV je Fläche).
//!
//! Lage am Spieler (Java): Der Punkt (8, 8, 8) liegt in der Mitte des Rückens. Rücken = +z, links = kleineres x.
use crate::skinmesh::{self as M, M4};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub const MAX_ELEMENTS: usize = 512;
pub const MAX_COORD: f32 = 256.0;
pub const MAX_BONES: usize = 128;
pub const MAX_CUBES: usize = 1024;
pub const MAX_BEDROCK_COORD: f32 = 1024.0;
pub const MAX_FRAMES: u32 = 60;
pub const MAX_ANIM_PIXELS: u64 = 15_728_640;
pub const MAX_MODEL_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TEXTURE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_SIDE_BYTES: usize = 1024 * 1024;
pub const MAX_NAME_LEN: usize = 40;

/// Reihenfolge der Flächen (wie DIRS in wingmodel.js)
pub const DIRS: [&str; 6] = ["north", "east", "south", "west", "up", "down"];

fn nums3(v: &Value) -> Option<[f32; 3]> {
    let a = v.as_array()?;
    if a.len() != 3 { return None; }
    let mut o = [0.0f32; 3];
    for (i, x) in a.iter().enumerate() { let f = x.as_f64()? as f32; if !f.is_finite() { return None; } o[i] = f; }
    Some(o)
}
fn nums2(v: &Value) -> Option<[f32; 2]> { let a = v.as_array()?; if a.len() != 2 { return None; } Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32]) }
fn nums4(v: &Value) -> Option<[f32; 4]> {
    let a = v.as_array()?;
    if a.len() != 4 { return None; }
    Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32, a[3].as_f64()? as f32])
}

// =====================================================================================================================
// Modelle
// =====================================================================================================================
#[derive(Clone, Debug)]
pub struct JFace { pub uv: [f32; 4], pub rotation: i32 }
#[derive(Clone, Debug)]
pub struct JRot { pub origin: [f32; 3], pub axis: u8, pub angle: f32 }
#[derive(Clone, Debug)]
pub struct Element { pub from: [f32; 3], pub to: [f32; 3], pub rotation: Option<JRot>, pub faces: [Option<JFace>; 6] }

#[derive(Clone, Debug)]
pub enum CubeUv { Box([f32; 2]), Faces([Option<([f32; 2], [f32; 2])>; 6]) }
#[derive(Clone, Debug)]
pub struct Cube { pub origin: [f32; 3], pub size: [f32; 3], pub inflate: f32, pub rotation: [f32; 3], pub pivot: Option<[f32; 3]>, pub uv: CubeUv }
#[derive(Clone, Debug)]
pub struct Bone { pub name: String, pub parent: Option<String>, pub pivot: [f32; 3], pub rotation: [f32; 3], pub cubes: Vec<Cube> }

#[derive(Clone, Debug)]
#[allow(dead_code)] // reference/offset: Info über das entfernte Player-Referenzmodell (Tests)
pub enum WingModel {
    Java { elements: Vec<Element>, frame_ms: Option<u32> },
    Bedrock { tex_w: f32, tex_h: f32, bones: Vec<Bone>, reference: Vec<String>, offset: [f32; 3] },
}

impl WingModel {
    pub fn is_bedrock(&self) -> bool { matches!(self, WingModel::Bedrock { .. }) }
    pub fn format(&self) -> &'static str { if self.is_bedrock() { "bedrock" } else { "java" } }
    /// Vorschlag des Modells für die Anzeigedauer pro Bild („frame_ms“, nur Java)
    pub fn frame_ms(&self) -> Option<u32> { match self { WingModel::Java { frame_ms, .. } => *frame_ms, _ => None } }
    /// Kurzbeschreibung für Karten und Seitenleiste: Java = Elemente, Bedrock = Knochen und Würfel
    pub fn count_text(&self) -> String {
        match self {
            WingModel::Java { elements, .. } => format!("{} Elemente", elements.len()),
            WingModel::Bedrock { bones, .. } => format!("{} Knochen · {} Würfel", bones.len(), bones.iter().map(|b| b.cubes.len()).sum::<usize>()),
        }
    }
}

pub fn is_bedrock_json(m: &Value) -> bool {
    m.get("minecraft:geometry").map(|v| v.is_array()).unwrap_or(false)
        || m.as_object().map(|o| o.keys().any(|k| k.starts_with("geometry."))).unwrap_or(false)
        || m.get("bones").map(|v| v.is_array()).unwrap_or(false)
}

/// Vorgabe-UV wie in Minecraft, wenn eine Fläche kein "uv" hat
fn default_uv(dir: &str, f: [f32; 3], t: [f32; 3]) -> [f32; 4] {
    let ([x1, y1, z1], [x2, y2, z2]) = (f, t);
    match dir {
        "north" => [16.0 - x2, 16.0 - y2, 16.0 - x1, 16.0 - y1],
        "south" => [x1, 16.0 - y2, x2, 16.0 - y1],
        "east" => [16.0 - z2, 16.0 - y2, 16.0 - z1, 16.0 - y1],
        "west" => [z1, 16.0 - y2, z2, 16.0 - y1],
        "up" => [x1, z1, x2, z2],
        _ => [x1, 16.0 - z2, x2, 16.0 - z1],
    }
}

/// Prüft ein Modell (Text) und gibt es bereinigt zurück
pub fn parse_model(text: &str) -> Result<WingModel> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| anyhow!("Die Modell-Datei ist kein gültiges JSON."))?;
    parse_model_value(&v)
}

pub fn parse_model_value(m: &Value) -> Result<WingModel> {
    if !m.is_object() { bail!("Die Modell-Datei ist kein gültiges Minecraft-Modell."); }
    if is_bedrock_json(m) { return parse_bedrock(m); }
    let Some(els) = m.get("elements").and_then(|e| e.as_array()) else {
        bail!("Im Modell fehlt die Liste \"elements\" (Java Block/Item) bzw. \"bones\" (Bedrock .geo.json).");
    };
    if m.get("meta").is_some() && m.get("resolution").is_some() { bail!("Das ist ein Blockbench-Projekt (.bbmodel). Exportiere es als „Java Block/Item“ (.json)."); }
    if els.is_empty() { bail!("Das Modell hat keine Elemente."); }
    if els.len() > MAX_ELEMENTS { bail!("Das Modell hat zu viele Elemente ({}, maximal {MAX_ELEMENTS}).", els.len()); }
    let mut elements = vec![];
    for (i, e) in els.iter().enumerate() {
        let n = i + 1;
        let (Some(f), Some(t)) = (e.get("from").and_then(nums3), e.get("to").and_then(nums3)) else { bail!("Element {n}: \"from\" und \"to\" müssen je drei Zahlen sein."); };
        if f.iter().chain(t.iter()).any(|v| v.abs() > MAX_COORD) { bail!("Element {n}: Koordinaten außerhalb von ±{MAX_COORD}."); }
        let from = [f[0].min(t[0]), f[1].min(t[1]), f[2].min(t[2])];
        let to = [f[0].max(t[0]), f[1].max(t[1]), f[2].max(t[2])];
        let mut rotation = None;
        if let Some(r) = e.get("rotation").filter(|r| r.is_object()) {
            let angle = r.get("angle").map(|a| a.as_f64().unwrap_or(f64::NAN)).unwrap_or(0.0);
            let axis = r.get("axis").and_then(|a| a.as_str()).and_then(|a| match a { "x" => Some(0u8), "y" => Some(1), "z" => Some(2), _ => None });
            if angle != 0.0 && angle.is_finite() && axis.is_none() { bail!("Element {n}: Die Drehung braucht eine Achse (x, y oder z)."); }
            let origin = match r.get("origin") { None | Some(Value::Null) => Some([8.0, 8.0, 8.0]), Some(o) => nums3(o) };
            let (Some(origin), true) = (origin, angle.is_finite()) else { bail!("Element {n}: Ungültige Drehung."); };
            if angle != 0.0 { rotation = Some(JRot { origin, axis: axis.unwrap_or(0), angle: angle as f32 }); }
        }
        let mut faces: [Option<JFace>; 6] = Default::default();
        for (di, d) in DIRS.iter().enumerate() {
            let Some(fv) = e.get("faces").and_then(|f| f.get(*d)).filter(|f| f.is_object()) else { continue };
            let uv = match fv.get("uv") { None | Some(Value::Null) => default_uv(d, from, to), Some(u) => nums4(u).ok_or_else(|| anyhow!("Element {n}, Fläche {d}: \"uv\" muss vier Zahlen enthalten."))? };
            let rot = fv.get("rotation").and_then(|r| r.as_f64()).unwrap_or(0.0) as i32;
            if ![0, 90, 180, 270].contains(&rot) { bail!("Element {n}, Fläche {d}: Ungültige UV-Drehung ({rot})."); }
            faces[di] = Some(JFace { uv, rotation: rot });
        }
        if faces.iter().any(|f| f.is_some()) { elements.push(Element { from, to, rotation, faces }); }
    }
    if elements.is_empty() { bail!("Das Modell hat keine sichtbaren Flächen (keine \"faces\")."); }
    // optionaler Tempo-Vorschlag für animierte Texturen (nur Voreinstellung)
    let frame_ms = m.get("frame_ms").and_then(|v| v.as_f64()).filter(|f| f.is_finite() && *f >= 20.0 && *f <= 1000.0).map(|f| f.round() as u32);
    Ok(WingModel::Java { elements, frame_ms })
}

// ---- Player-Referenz (Hilfsmodell aus Blockbench) ----------------------------------------------------------------
fn is_ref_name(n: &str) -> bool {
    matches!(n.to_lowercase().replace([' ', '_', '-'], "").as_str(), "player" | "playermodel" | "steve" | "alex" | "reference" | "referenz" | "ref" | "dummy")
}
fn is_ref_part(n: &str) -> bool {
    let l = n.to_lowercase();
    ["head", "hat", "body", "jacket", "arm", "leg"].iter().any(|p| l.starts_with(p))
        || ["left", "right"].iter().any(|s| { let r = l.strip_prefix(s).map(|x| x.trim_start_matches([' ', '_', '-'])); r.map(|x| ["arm", "leg", "sleeve", "pants"].iter().any(|p| x.starts_with(p))).unwrap_or(false) })
}
const VANILLA_BODY: [f32; 3] = [-4.0, 12.0, -2.0];
fn same_size(c: &Value, s: [f32; 3]) -> bool { c.get("size").and_then(nums3).map(|z| z.iter().zip(s).all(|(a, b)| (a - b).abs() < 1e-6)).unwrap_or(false) }
fn cubes_of(b: &Value) -> &[Value] { b.get("cubes").and_then(|c| c.as_array()).map(|v| v.as_slice()).unwrap_or(&[]) }
fn looks_like_player(b: &Value) -> bool { let cs = cubes_of(b); cs.iter().any(|c| same_size(c, [8.0, 12.0, 4.0])) && cs.iter().any(|c| same_size(c, [8.0, 8.0, 8.0])) }

/// Entfernt das Player-Referenzmodell; gibt (übrige Knochen, entfernte Namen, Versatz) zurück
fn split_reference(bones: &[Value]) -> (Vec<Value>, Vec<String>, [f32; 3]) {
    let name_of = |b: &Value| b.get("name").and_then(|n| n.as_str()).map(String::from);
    let mut refs: HashSet<String> = bones.iter().filter(|b| name_of(b).map(|n| is_ref_name(&n) || looks_like_player(b)).unwrap_or(false)).filter_map(name_of).collect();
    if refs.is_empty() { return (bones.to_vec(), vec![], [0.0; 3]); }
    loop {
        let mut changed = false;
        for b in bones {
            let Some(n) = name_of(b) else { continue };
            if refs.contains(&n) { continue; }
            if b.get("parent").and_then(|p| p.as_str()).map(|p| refs.contains(p)).unwrap_or(false) && is_ref_part(&n) { refs.insert(n); changed = true; }
        }
        if !changed { break; }
    }
    let removed: Vec<&Value> = bones.iter().filter(|b| name_of(b).map(|n| refs.contains(&n)).unwrap_or(false)).collect();
    let mut offset = [0.0f32; 3];
    'o: for b in &removed {
        for c in cubes_of(b) {
            if same_size(c, [8.0, 12.0, 4.0]) { if let Some(o) = c.get("origin").and_then(nums3) { offset = [o[0] - VANILLA_BODY[0], o[1] - VANILLA_BODY[1], o[2] - VANILLA_BODY[2]]; break 'o; } }
        }
    }
    let shift = |v: &Value| -> Value { match nums3(v) { Some(p) => serde_json::json!([p[0] - offset[0], p[1] - offset[1], p[2] - offset[2]]), None => v.clone() } };
    let kept = bones.iter().filter(|b| !name_of(b).map(|n| refs.contains(&n)).unwrap_or(false)).map(|b| {
        let mut out = b.clone();
        if let Some(o) = out.as_object_mut() {
            if o.get("parent").and_then(|p| p.as_str()).map(|p| refs.contains(p)).unwrap_or(false) { o.remove("parent"); }
            if let Some(p) = o.get("pivot").filter(|p| nums3(p).is_some()).map(&shift) { o.insert("pivot".into(), p); }
            if let Some(cs) = o.get_mut("cubes").and_then(|c| c.as_array_mut()) {
                for c in cs.iter_mut() {
                    if let Some(co) = c.as_object_mut() {
                        if let Some(x) = co.get("origin").map(&shift) { co.insert("origin".into(), x); }
                        if let Some(p) = co.get("pivot").filter(|p| nums3(p).is_some()).map(&shift) { co.insert("pivot".into(), p); }
                    }
                }
            }
        }
        out
    }).collect();
    (kept, removed.iter().filter_map(|b| name_of(b)).collect(), offset)
}

fn parse_bedrock(m: &Value) -> Result<WingModel> {
    let (g, desc): (Value, Value) = if let Some(a) = m.get("minecraft:geometry").and_then(|v| v.as_array()) {
        let g = a.first().cloned().unwrap_or(Value::Null);
        let d = g.get("description").cloned().unwrap_or(Value::Null);
        (g, d)
    } else if m.get("bones").map(|b| b.is_array()).unwrap_or(false) { (m.clone(), Value::Null) }
    else {
        let k = m.as_object().and_then(|o| o.keys().find(|k| k.starts_with("geometry.")).cloned());
        let g = k.and_then(|k| m.get(&k).cloned()).unwrap_or(Value::Null);
        let d = serde_json::json!({ "texture_width": g.get("texturewidth"), "texture_height": g.get("textureheight") });
        (g, d)
    };
    let bones_v = g.get("bones").and_then(|b| b.as_array()).filter(|b| !b.is_empty()).ok_or_else(|| anyhow!("Im Bedrock-Modell fehlen die Knochen (\"bones\")."))?;
    let (kept, removed, offset) = split_reference(bones_v);
    if kept.is_empty() || !kept.iter().any(|b| !cubes_of(b).is_empty()) {
        bail!(if removed.is_empty() { "Das Bedrock-Modell enthält keine Würfel." } else { "Im Modell ist nur das Player-Referenzmodell, aber keine Wings." });
    }
    if kept.len() > MAX_BONES { bail!("Das Modell hat zu viele Knochen ({}, maximal {MAX_BONES}).", kept.len()); }
    let dim = |k: &str| desc.get(k).and_then(|v| v.as_f64()).filter(|v| *v > 0.0).unwrap_or(64.0) as f32;
    let (tex_w, tex_h) = (dim("texture_width"), dim("texture_height"));
    let mut names = HashSet::new();
    let mut cube_count = 0usize;
    let mut bones = vec![];
    for (i, b) in kept.iter().enumerate() {
        let name = b.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).ok_or_else(|| anyhow!("Knochen {} hat keinen Namen.", i + 1))?.to_string();
        if !names.insert(name.clone()) { bail!("Der Knochenname \"{name}\" kommt doppelt vor."); }
        let mut cubes = vec![];
        for c in cubes_of(b) {
            let (Some(origin), Some(size)) = (c.get("origin").and_then(nums3), c.get("size").and_then(nums3)) else { bail!("Knochen \"{name}\": Ein Würfel braucht \"origin\" und \"size\" (je drei Zahlen)."); };
            if origin.iter().chain(size.iter()).any(|v| v.abs() > MAX_BEDROCK_COORD) { bail!("Knochen \"{name}\": Koordinaten außerhalb von ±{MAX_BEDROCK_COORD}."); }
            let uv = match c.get("uv") {
                Some(u) if nums2(u).is_some() => CubeUv::Box(nums2(u).unwrap()),
                Some(u) if u.is_object() => {
                    let mut f: [Option<([f32; 2], [f32; 2])>; 6] = Default::default();
                    for (di, d) in DIRS.iter().enumerate() {
                        if let Some(fv) = u.get(*d) { if let Some(p) = fv.get("uv").and_then(nums2) { f[di] = Some((p, fv.get("uv_size").and_then(nums2).unwrap_or([0.0, 0.0]))); } }
                    }
                    CubeUv::Faces(f)
                }
                _ => CubeUv::Box([0.0, 0.0]),
            };
            cubes.push(Cube { origin, size, inflate: c.get("inflate").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                rotation: c.get("rotation").and_then(nums3).unwrap_or([0.0; 3]), pivot: c.get("pivot").and_then(nums3), uv });
            cube_count += 1;
        }
        bones.push(Bone { name, parent: b.get("parent").and_then(|p| p.as_str()).map(String::from), pivot: b.get("pivot").and_then(nums3).unwrap_or([0.0; 3]),
            rotation: b.get("rotation").and_then(nums3).unwrap_or([0.0; 3]), cubes });
    }
    if cube_count > MAX_CUBES { bail!("Das Modell hat zu viele Würfel ({cube_count}, maximal {MAX_CUBES})."); }
    if cube_count == 0 { bail!("Das Bedrock-Modell enthält keine Würfel."); }
    for b in bones.iter_mut() { if let Some(p) = &b.parent { if !names.contains(p) { b.parent = None; } } } // unbekannter Elternknoten: wie Wurzel
    Ok(WingModel::Bedrock { tex_w, tex_h, bones, reference: removed, offset })
}

// =====================================================================================================================
// Geometrie
// =====================================================================================================================
/// Zu welchem beweglichen Teil eine Fläche gehört
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WPart { Left, Right, Center, Bone(usize) }

/// Fläche in Koordinaten der Spielerfigur: 4 Ecken (oben-links, oben-rechts, unten-rechts, unten-links, von außen gesehen).
/// Bedrock: Ecken im Raum des Knochens (Ruhepose); die Bewegung kommt aus `Rig::matrices`.
#[derive(Clone, Debug)]
pub struct WFace { pub part: WPart, pub corners: [[f32; 3]; 4], pub uv: [[f32; 2]; 4], pub shade: f32 }

/// Ecken und Normale je Java-Fläche
fn face_corners(d: &str, f: [f32; 3], t: [f32; 3]) -> ([[f32; 3]; 4], [f32; 3]) {
    let ([x1, y1, z1], [x2, y2, z2]) = (f, t);
    match d {
        "north" => ([[x2, y2, z1], [x1, y2, z1], [x1, y1, z1], [x2, y1, z1]], [0., 0., -1.]),
        "south" => ([[x1, y2, z2], [x2, y2, z2], [x2, y1, z2], [x1, y1, z2]], [0., 0., 1.]),
        "east" => ([[x2, y2, z2], [x2, y2, z1], [x2, y1, z1], [x2, y1, z2]], [1., 0., 0.]),
        "west" => ([[x1, y2, z1], [x1, y2, z2], [x1, y1, z2], [x1, y1, z1]], [-1., 0., 0.]),
        "up" => ([[x1, y2, z1], [x2, y2, z1], [x2, y2, z2], [x1, y2, z2]], [0., 1., 0.]),
        _ => ([[x1, y1, z2], [x2, y1, z2], [x2, y1, z1], [x1, y1, z1]], [0., -1., 0.]),
    }
}

/// Drehung eines Punkts um eine Achse durch origin (Standard-Rechtsdrehung wie in Minecraft)
fn rotate(p: [f32; 3], rot: &Option<JRot>) -> [f32; 3] {
    let Some(r) = rot else { return p };
    let (s, c) = r.angle.to_radians().sin_cos();
    let (x, y, z) = (p[0] - r.origin[0], p[1] - r.origin[1], p[2] - r.origin[2]);
    let o = match r.axis { 0 => [x, y * c - z * s, y * s + z * c], 1 => [x * c + z * s, y, -x * s + z * c], _ => [x * c - y * s, x * s + y * c, z] };
    [o[0] + r.origin[0], o[1] + r.origin[1], o[2] + r.origin[2]]
}
fn rotate_dir(n: [f32; 3], rot: &Option<JRot>) -> [f32; 3] { match rot { Some(r) => rotate(n, &Some(JRot { origin: [0.0; 3], axis: r.axis, angle: r.angle })), None => n } }

/// Modell-Koordinaten -> Koordinaten der Spielerfigur: Rücken-Mitte (8,8,8) -> (0, 2, -2)
fn to_player(p: [f32; 3]) -> [f32; 3] { [8.0 - p[0], p[1] - 6.0, 6.0 - p[2]] }

fn shade_of(n: [f32; 3]) -> f32 { (0.8 + 0.12 * n[2].abs() + 0.2 * n[1]).clamp(0.55, 1.0) }

/// Alle Flächen des Modells. UV-Werte sind auf EIN Bild der Textur normiert (0 … 1).
pub fn build_faces(model: &WingModel) -> Vec<WFace> {
    match model {
        WingModel::Java { elements, .. } => {
            let mut out = vec![];
            for e in elements {
                let rc = [rotate(e.from, &e.rotation), rotate(e.to, &e.rotation)];
                let mx = (rc[0][0] + rc[1][0]) / 2.0;
                let part = if (mx - 8.0).abs() < 0.5 { WPart::Center } else if mx < 8.0 { WPart::Left } else { WPart::Right };
                for (di, d) in DIRS.iter().enumerate() {
                    let Some(face) = &e.faces[di] else { continue };
                    let (c, n) = face_corners(d, e.from, e.to);
                    let [u1, v1, u2, v2] = face.uv;
                    let base = [[u1, v1], [u2, v1], [u2, v2], [u1, v2]];
                    let k = (face.rotation / 90) as usize;
                    let nn = rotate_dir(n, &e.rotation);
                    let pn = [-nn[0], nn[1], -nn[2]];
                    let mut corners = [[0.0; 3]; 4];
                    let mut uv = [[0.0; 2]; 4];
                    for i in 0..4 {
                        corners[i] = to_player(rotate(c[i], &e.rotation));
                        let b = base[(i + 4 - k) % 4];
                        uv[i] = [b[0] / 16.0, b[1] / 16.0];
                    }
                    out.push(WFace { part, corners, uv, shade: shade_of(pn) });
                }
            }
            out
        }
        WingModel::Bedrock { tex_w, tex_h, bones, .. } => {
            let mut out = vec![];
            for (bi, b) in bones.iter().enumerate() {
                for cube in &b.cubes {
                    let g = cube.inflate;
                    let lo = [cube.origin[0] - g, cube.origin[1] - g, cube.origin[2] - g];
                    let hi = [cube.origin[0] + cube.size[0] + g, cube.origin[1] + cube.size[1] + g, cube.origin[2] + cube.size[2] + g];
                    let cpv = bc(cube.pivot.unwrap_or([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]));
                    let cr = rot_angles(cube.rotation);
                    for (di, d) in DIRS.iter().enumerate() {
                        let Some([u0, v0, w, h]) = bedrock_uv(cube, di) else { continue };
                        let (c, n) = bedrock_face(d, lo, hi);
                        let nr = rot3([n[0], n[1], -n[2]], [0.0; 3], cr);
                        let cuv = [[u0, v0], [u0 + w, v0], [u0 + w, v0 + h], [u0, v0 + h]];
                        let mut corners = [[0.0; 3]; 4];
                        let mut uv = [[0.0; 2]; 4];
                        for i in 0..4 {
                            corners[i] = rot3(bc(c[i]), cpv, cr);
                            uv[i] = [cuv[i][0] / tex_w, cuv[i][1] / tex_h];
                        }
                        out.push(WFace { part: WPart::Bone(bi), corners, uv, shade: shade_of(nr) });
                    }
                }
            }
            out
        }
    }
}

/// Bedrock-Koordinaten -> Koordinaten der Spielerfigur (x links, y oben, z vorn): Körpermittelpunkt (y = 18) wird y = 2, z kehrt um
fn bc(p: [f32; 3]) -> [f32; 3] { [p[0], p[1] - 16.0, -p[2]] }
/// gespiegelte z-Achse: Drehungen um x und y kehren ihr Vorzeichen um
fn rot_angles(r: [f32; 3]) -> [f32; 3] { [-r[0], -r[1], r[2]] }

/// Drehung (Reihenfolge: erst x, dann y, dann z) eines Punkts um einen Drehpunkt
fn rot3(p: [f32; 3], pv: [f32; 3], a: [f32; 3]) -> [f32; 3] {
    let (mut x, mut y, mut z) = (p[0] - pv[0], p[1] - pv[1], p[2] - pv[2]);
    if a[0] != 0.0 { let (s, c) = a[0].to_radians().sin_cos(); (y, z) = (y * c - z * s, y * s + z * c); }
    if a[1] != 0.0 { let (s, c) = a[1].to_radians().sin_cos(); (x, z) = (x * c + z * s, -x * s + z * c); }
    if a[2] != 0.0 { let (s, c) = a[2].to_radians().sin_cos(); (x, y) = (x * c - y * s, x * s + y * c); }
    [x + pv[0], y + pv[1], z + pv[2]]
}

/// Ecken je Bedrock-Fläche (Box-UV: Norden = Vorderseite, u wächst nach +x; „east“ liegt bei x klein)
fn bedrock_face(d: &str, lo: [f32; 3], hi: [f32; 3]) -> ([[f32; 3]; 4], [f32; 3]) {
    let ([x1, y1, z1], [x2, y2, z2]) = (lo, hi);
    match d {
        "north" => ([[x1, y2, z1], [x2, y2, z1], [x2, y1, z1], [x1, y1, z1]], [0., 0., -1.]),
        "south" => ([[x2, y2, z2], [x1, y2, z2], [x1, y1, z2], [x2, y1, z2]], [0., 0., 1.]),
        "east" => ([[x1, y2, z2], [x1, y2, z1], [x1, y1, z1], [x1, y1, z2]], [-1., 0., 0.]),
        "west" => ([[x2, y2, z1], [x2, y2, z2], [x2, y1, z2], [x2, y1, z1]], [1., 0., 0.]),
        "up" => ([[x1, y2, z2], [x2, y2, z2], [x2, y2, z1], [x1, y2, z1]], [0., 1., 0.]),
        _ => ([[x1, y1, z1], [x2, y1, z1], [x2, y1, z2], [x1, y1, z2]], [0., -1., 0.]),
    }
}
/// UV-Rechteck [u, v, Breite, Höhe] (in Texturpixeln) einer Fläche (di = Index in DIRS)
fn bedrock_uv(cube: &Cube, di: usize) -> Option<[f32; 4]> {
    match &cube.uv {
        CubeUv::Faces(f) => f[di].and_then(|(uv, sz)| if sz[0] != 0.0 || sz[1] != 0.0 { Some([uv[0], uv[1], sz[0], sz[1]]) } else { None }),
        CubeUv::Box([u, v]) => {
            let [w, h, d] = cube.size;
            Some(match DIRS[di] {
                "north" => [u + d, v + d, w, h],
                "east" => [*u, v + d, d, h],
                "south" => [u + d + w + d, v + d, w, h],
                "west" => [u + d + w, v + d, d, h],
                "up" => [u + d, *v, w, d],
                _ => [u + d + w, *v, w, d],
            })
        }
    }
}

/// Größe der Wings: größter Abstand von der Drehachse (R, mit 12 % Reserve fürs Flattern) und größte Höhe (Y) – für den Kameraabstand
pub fn extent(faces: &[WFace]) -> (f32, f32) {
    let (mut r, mut y) = (0.0f32, 0.0f32);
    for f in faces { for c in f.corners { r = r.max(c[0].hypot(c[2])); y = y.max(c[1].abs()); } }
    (r * 1.12, y)
}

// =====================================================================================================================
// Molang (kleiner, sicherer Auswerter: nur Zahlen, + - * /, Klammern, math.* und q.life_time; kein eval)
// =====================================================================================================================
#[derive(Clone, Debug)]
pub enum Ex { Num(f32), Neg(Box<Ex>), Bin(u8, Box<Ex>, Box<Ex>), Call(String, Vec<Ex>), Life, Pi, Zero }

impl Ex {
    pub fn eval(&self, t: f32) -> f32 {
        match self {
            Ex::Num(n) => *n,
            Ex::Neg(a) => -a.eval(t),
            Ex::Bin(op, a, b) => {
                let (x, y) = (a.eval(t), b.eval(t));
                match op { b'+' => x + y, b'-' => x - y, b'*' => x * y, _ => if y != 0.0 { x / y } else { 0.0 } }
            }
            Ex::Call(f, args) => {
                let a: Vec<f32> = args.iter().map(|e| e.eval(t)).collect();
                let g = |i: usize| a.get(i).copied().unwrap_or(0.0);
                let v = match f.as_str() {
                    "cos" => g(0).to_radians().cos(), "sin" => g(0).to_radians().sin(), "abs" => g(0).abs(), "sqrt" => g(0).sqrt(),
                    "floor" => g(0).floor(), "ceil" => g(0).ceil(), "round" => g(0).round(),
                    "min" => a.iter().copied().fold(f32::INFINITY, f32::min), "max" => a.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                    "pow" => g(0).powf(g(1)), "exp" => g(0).exp(),
                    "clamp" => g(0).max(g(1)).min(g(2)), "lerp" => g(0) + (g(1) - g(0)) * g(2),
                    "mod" => if g(1) != 0.0 { g(0) % g(1) } else { 0.0 },
                    "random" => g(0) + (if a.len() > 1 { g(1) } else { 1.0 } - g(0)) * 0.5, // für die Vorschau deterministisch (Mitte)
                    _ => 0.0,
                };
                if v.is_finite() { v } else { 0.0 }
            }
            Ex::Life => t,
            Ex::Pi => std::f32::consts::PI,
            Ex::Zero => 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok { Num(f32), Id(String), Op(u8) }

fn tokenize(text: &str) -> Option<Vec<Tok>> {
    let b = text.as_bytes();
    let mut i = 0;
    let mut out = vec![];
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() { i += 1; continue; }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).map(|d| d.is_ascii_digit()).unwrap_or(false)) {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() { i += 1; }
            if i < b.len() && b[i] == b'.' { i += 1; while i < b.len() && b[i].is_ascii_digit() { i += 1; } }
            out.push(Tok::Num(text[s..i].parse().ok()?));
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.') { i += 1; }
            out.push(Tok::Id(text[s..i].to_lowercase()));
        } else if b"+-*/(),".contains(&c) { out.push(Tok::Op(c)); i += 1; }
        else { return None; }
    }
    Some(out)
}

struct Parser { t: Vec<Tok>, i: usize, depth: usize }
impl Parser {
    fn peek_op(&self) -> Option<u8> { match self.t.get(self.i) { Some(Tok::Op(o)) => Some(*o), _ => None } }
    fn expr(&mut self) -> Option<Ex> {
        let mut l = self.term()?;
        while let Some(o @ (b'+' | b'-')) = self.peek_op() { self.i += 1; let r = self.term()?; l = Ex::Bin(o, Box::new(l), Box::new(r)); }
        Some(l)
    }
    fn term(&mut self) -> Option<Ex> {
        let mut l = self.factor()?;
        while let Some(o @ (b'*' | b'/')) = self.peek_op() { self.i += 1; let r = self.factor()?; l = Ex::Bin(o, Box::new(l), Box::new(r)); }
        Some(l)
    }
    fn factor(&mut self) -> Option<Ex> {
        self.depth += 1;
        if self.depth > 40 { return None; }
        let t = self.t.get(self.i)?.clone();
        self.i += 1;
        let out = match t {
            Tok::Num(n) => Ex::Num(n),
            Tok::Op(b'-') => Ex::Neg(Box::new(self.factor()?)),
            Tok::Op(b'+') => self.factor()?,
            Tok::Op(b'(') => { let e = self.expr()?; if self.peek_op() != Some(b')') { return None; } self.i += 1; e }
            Tok::Id(id) => {
                if self.peek_op() == Some(b'(') {
                    self.i += 1;
                    let mut args = vec![];
                    if self.peek_op() == Some(b')') { self.i += 1; }
                    else { loop { args.push(self.expr()?); match self.t.get(self.i)? { Tok::Op(b')') => { self.i += 1; break; } Tok::Op(b',') => self.i += 1, _ => return None } } }
                    match id.strip_prefix("math.") { Some(f) => Ex::Call(f.to_string(), args), None => Ex::Zero }
                } else if id == "q.life_time" || id == "query.life_time" { Ex::Life }
                else if id == "math.pi" { Ex::Pi }
                else { Ex::Zero } // andere Abfragen (q.is_swimming …) und Variablen: 0
            }
            _ => return None,
        };
        self.depth -= 1;
        Some(out)
    }
}

/// Molang-Ausdruck (Zahl oder Text) -> Ausdruck. Unbekanntes ergibt 0, kaputte Ausdrücke 0.
pub fn compile_molang(v: &Value) -> Ex {
    match v {
        Value::Number(n) => Ex::Num(n.as_f64().unwrap_or(0.0) as f32),
        Value::Null => Ex::Num(0.0),
        _ => {
            let text = match v { Value::String(s) => s.trim().to_string(), o => o.to_string() };
            if let Ok(n) = text.parse::<f32>() { if text.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') { return Ex::Num(n); } }
            if text.len() > 400 { return Ex::Zero; }
            let Some(toks) = tokenize(&text) else { return Ex::Zero };
            let mut p = Parser { t: toks, i: 0, depth: 0 };
            match p.expr() { Some(e) if p.i == p.t.len() => e, _ => Ex::Zero }
        }
    }
}

// =====================================================================================================================
// Animation (.anim.json): Molang-Ausdrücke und Keyframes (linear/catmullrom)
// =====================================================================================================================
type V3 = [Ex; 3];

#[derive(Clone, Debug)]
struct Pt { t: f32, post: V3, pre: Option<V3>, smooth: bool }
#[derive(Clone, Debug)]
enum Chan { Const(V3), Keys(Vec<Pt>) }

#[derive(Clone, Copy, Debug, Default)]
pub struct BoneAnim { pub rotation: Option<[f32; 3]>, pub position: Option<[f32; 3]>, pub scale: Option<[f32; 3]> }

#[derive(Clone, Debug)]
pub struct Animation { length: f32, looped: bool, bones: Vec<(String, [Option<Chan>; 3])> }

fn vec3_ex(v: &Value) -> Option<V3> {
    match v {
        Value::Array(a) if !a.is_empty() => Some([0, 1, 2].map(|i| compile_molang(a.get(i).unwrap_or(&Value::Null)))),
        Value::Number(_) | Value::String(_) => { let e = compile_molang(v); Some([e.clone(), e.clone(), e]) }
        _ => None,
    }
}

fn point_of(v: &Value) -> Option<(V3, Option<V3>, bool)> {
    if let Value::Object(o) = v {
        let post = vec3_ex(o.get("post").or_else(|| o.get("vector")).or_else(|| o.get("pre"))?)?;
        let pre = if o.contains_key("pre") && o.contains_key("post") { vec3_ex(&o["pre"]) } else { None };
        Some((post, pre, o.get("lerp_mode").and_then(|m| m.as_str()) == Some("catmullrom")))
    } else { vec3_ex(v).map(|p| (p, None, false)) }
}

fn chan_of(v: &Value) -> Option<Chan> {
    if v.is_null() { return None; }
    if let Value::Object(o) = v {
        if !o.contains_key("vector") && !o.contains_key("post") && !o.contains_key("pre") {
            let mut keys: Vec<(f32, &Value)> = o.iter().filter_map(|(k, val)| { let t = k.trim(); if t.is_empty() { return None; } t.parse::<f32>().ok().filter(|f| f.is_finite()).map(|f| (f, val)) }).collect();
            keys.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let pts: Vec<Pt> = keys.into_iter().take(512).filter_map(|(t, val)| point_of(val).map(|(post, pre, smooth)| Pt { t, post, pre, smooth })).collect();
            return match pts.len() { 0 => None, 1 => Some(Chan::Const(pts.into_iter().next().unwrap().post)), _ => Some(Chan::Keys(pts)) };
        }
    }
    point_of(v).map(|(post, _, _)| Chan::Const(post))
}

fn ev3(v: &V3, t: f32) -> [f32; 3] { [v[0].eval(t), v[1].eval(t), v[2].eval(t)] }

impl Animation {
    /// Bevorzugt "main", sonst idle/main/default, sonst die erste Animation
    pub fn compile(anim_json: &Value) -> Option<Animation> {
        let anims = anim_json.get("animations")?.as_object()?;
        let key = if anims.contains_key("main") { "main".to_string() } else {
            anims.keys().find(|k| { let l = k.to_lowercase(); l.contains("idle") || l.contains("main") || l.contains("default") }).or_else(|| anims.keys().next())?.clone()
        };
        let a = anims.get(&key)?;
        let bones = a.get("bones")?.as_object()?;
        let length = a.get("animation_length").and_then(|v| v.as_f64()).filter(|l| *l > 0.0).unwrap_or(0.0) as f32;
        let looped = a.get("loop").and_then(|v| v.as_bool()) == Some(true);
        let mut out = vec![];
        for (name, b) in bones {
            if !b.is_object() { continue; }
            out.push((name.clone(), [chan_of(&b["rotation"]), chan_of(&b["position"]), chan_of(&b["scale"])]));
        }
        Some(Animation { length, looped, bones: out })
    }

    fn anim_time(&self, t: f32) -> f32 {
        if self.length > 0.0 { if self.looped { ((t % self.length) + self.length) % self.length } else { t.clamp(0.0, self.length) } } else { t }
    }

    fn eval_keys(&self, pts: &[Pt], c: f32, at: f32) -> [f32; 3] {
        let n = pts.len();
        if at <= pts[0].t { return ev3(&pts[0].post, c); }
        if at >= pts[n - 1].t { return ev3(&pts[n - 1].post, c); }
        let mut hi = 1;
        while pts[hi].t <= at { hi += 1; }
        let lo = hi - 1;
        let (a, b) = (&pts[lo], &pts[hi]);
        let span = b.t - a.t;
        let f = if span > 1e-9 { (at - a.t) / span } else { 0.0 };
        let va = ev3(&a.post, c);
        let vb = ev3(b.pre.as_ref().unwrap_or(&b.post), c);
        if !(a.smooth || b.smooth) { return [0, 1, 2].map(|i| va[i] + (vb[i] - va[i]) * f); }
        // Catmull-Rom; bei einer Schleife, die am Ende wieder beim Anfangswert ankommt, läuft der Spline um die Naht herum
        let wrap = self.looped && self.length > 0.0 && n >= 3 && pts[0].t.abs() < 1e-6 && (pts[n - 1].t - self.length).abs() < 1e-6;
        let p0 = if lo > 0 { ev3(&pts[lo - 1].post, c) } else if wrap { ev3(&pts[n - 2].post, c) } else { va };
        let p3 = if hi < n - 1 { ev3(&pts[hi + 1].post, c) } else if wrap { ev3(&pts[1].post, c) } else { vb };
        let (t2, t3) = (f * f, f * f * f);
        [0, 1, 2].map(|i| 0.5 * (2.0 * va[i] + (-p0[i] + vb[i]) * f + (2.0 * p0[i] - 5.0 * va[i] + 4.0 * vb[i] - p3[i]) * t2 + (-p0[i] + 3.0 * va[i] - 3.0 * vb[i] + p3[i]) * t3))
    }

    fn chan_eval(&self, ch: &Option<Chan>, t: f32, at: f32) -> Option<[f32; 3]> {
        match ch { None => None, Some(Chan::Const(v)) => Some(ev3(v, t)), Some(Chan::Keys(p)) => Some(self.eval_keys(p, t, at)) }
    }

    /// Pose aller animierten Knochen zum Zeitpunkt t (Sekunden, q.life_time)
    pub fn sample(&self, t: f32) -> HashMap<&str, BoneAnim> {
        let at = self.anim_time(t);
        self.bones.iter().map(|(n, ch)| (n.as_str(), BoneAnim { rotation: self.chan_eval(&ch[0], t, at), position: self.chan_eval(&ch[1], t, at), scale: self.chan_eval(&ch[2], t, at) })).collect()
    }
}

// =====================================================================================================================
// Rig: Matrizen der Bedrock-Knochen je Bild
// =====================================================================================================================
pub struct Rig { order: Vec<usize>, parent: Vec<Option<usize>>, names: Vec<String>, pivot: Vec<[f32; 3]>, rot: Vec<[f32; 3]>, anim: Option<Animation> }

impl Rig {
    pub fn new(model: &WingModel, anim_json: Option<&Value>) -> Option<Rig> {
        let WingModel::Bedrock { bones, .. } = model else { return None };
        let by_name: HashMap<&str, usize> = bones.iter().enumerate().map(|(i, b)| (b.name.as_str(), i)).collect();
        let parent: Vec<Option<usize>> = bones.iter().map(|b| b.parent.as_deref().and_then(|p| by_name.get(p).copied())).collect();
        let mut order = vec![];
        let mut seen = vec![false; bones.len()];
        fn visit(i: usize, parent: &[Option<usize>], seen: &mut [bool], order: &mut Vec<usize>, depth: usize) {
            if seen[i] || depth > MAX_BONES { return; }
            if let Some(p) = parent[i] { visit(p, parent, seen, order, depth + 1); }
            if !seen[i] { seen[i] = true; order.push(i); }
        }
        for i in 0..bones.len() { visit(i, &parent, &mut seen, &mut order, 0); }
        Some(Rig {
            order, parent, names: bones.iter().map(|b| b.name.clone()).collect(),
            pivot: bones.iter().map(|b| bc(b.pivot)).collect(), rot: bones.iter().map(|b| rot_angles(b.rotation)).collect(),
            anim: anim_json.and_then(Animation::compile),
        })
    }

    /// Matrix je Knochen (Index wie in `WingModel::Bedrock::bones`). base = Matrix des Körpers (Rücken), t = Sekunden.
    pub fn matrices(&self, base: &M4, t: f32) -> Vec<M4> {
        let sample = self.anim.as_ref().map(|a| a.sample(t)).unwrap_or_default();
        let mut world: Vec<Option<M4>> = vec![None; self.names.len()];
        for &i in &self.order {
            let a = sample.get(self.names[i].as_str()).copied().unwrap_or_default();
            let pv = self.pivot[i];
            let rr = self.rot[i];
            let ar = a.rotation.map(rot_angles).unwrap_or([0.0; 3]);
            let pp = a.position.map(|p| [p[0], p[1], -p[2]]).unwrap_or([0.0; 3]);
            let sc = a.scale.unwrap_or([1.0, 1.0, 1.0]);
            let mut m = M::translate(pv[0], pv[1], pv[2]);
            m = M::mul(&m, &M::translate(pp[0], pp[1], pp[2]));
            m = M::mul(&m, &M::mul(&M::rot_z(rr[2] + ar[2]), &M::mul(&M::rot_y(rr[1] + ar[1]), &M::rot_x(rr[0] + ar[0]))));
            m = M::mul(&m, &M::scale(sc[0], sc[1], sc[2]));
            m = M::mul(&m, &M::translate(-pv[0], -pv[1], -pv[2]));
            let par = self.parent[i].and_then(|p| world[p]);
            world[i] = Some(M::mul(par.as_ref().unwrap_or(base), &m));
        }
        world.into_iter().map(|m| m.unwrap_or_else(M::ident)).collect()
    }
}

// =====================================================================================================================
// Bilddateien: Größe aus dem Kopf von PNG und WebP lesen (ohne die Datei zu entpacken) + .mcmeta
// =====================================================================================================================
pub fn image_size(b: &[u8], ext: &str) -> Result<(u32, u32)> {
    if ext.eq_ignore_ascii_case("png") {
        if b.len() < 24 || b[0] != 0x89 || b[1] != 0x50 { bail!("Das ist keine gültige PNG-Datei."); }
        let rd = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        return Ok((rd(16), rd(20)));
    }
    if ext.eq_ignore_ascii_case("webp") {
        if b.len() < 30 || &b[0..4] != b"RIFF" || &b[8..12] != b"WEBP" { bail!("Das ist keine gültige WebP-Datei."); }
        let u = |i: usize| b[i] as u32;
        return match &b[12..16] {
            b"VP8X" => Ok((1 + (u(24) | (u(25) << 8) | (u(26) << 16)), 1 + (u(27) | (u(28) << 8) | (u(29) << 16)))),
            b"VP8L" => { let v = u(21) | (u(22) << 8) | (u(23) << 16) | (u(24) << 24); Ok((1 + (v & 0x3fff), 1 + ((v >> 14) & 0x3fff))) }
            b"VP8 " => Ok(((u(26) | (u(27) << 8)) & 0x3fff, (u(28) | (u(29) << 8)) & 0x3fff)),
            _ => bail!("Diese WebP-Datei kann ich nicht lesen."),
        };
    }
    bail!("Nur PNG und WebP werden als Textur unterstützt.")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mcmeta { pub frametime: f32, pub width: Option<u32>, pub height: Option<u32>, pub frame_ms: u32 }

/// .mcmeta (Minecraft): { "animation": { "frametime": 2, "width": 1024, "height": 1024 } }. frametime in Ticks (1 Tick = 50 ms).
pub fn parse_mcmeta(text: &str) -> Result<Option<Mcmeta>> {
    if text.trim().is_empty() { return Ok(None); }
    let j: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| anyhow!("Die .mcmeta-Datei ist kein gültiges JSON."))?;
    let Some(a) = j.get("animation").filter(|a| a.is_object()) else { return Ok(None) };
    let pos = |k: &str| a.get(k).and_then(|v| v.as_f64()).filter(|v| *v > 0.0);
    let ft = pos("frametime").unwrap_or(1.0);
    Ok(Some(Mcmeta { frametime: ft as f32, width: pos("width").map(|v| v as u32), height: pos("height").map(|v| v as u32), frame_ms: ((ft * 50.0).round() as u32).clamp(20, 1000) }))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TexInfo { pub width: u32, pub height: u32, pub frames: u32 }

/// Textur-Größe prüfen. Ist die Textur höher als ein Bild, ist sie eine Animation: die Bilder liegen untereinander.
/// Ohne .mcmeta sind die Bilder quadratisch (Breite × Breite); mit .mcmeta gilt deren width/height.
/// Gibt Größe EINES Bildes und die Bilderzahl zurück.
pub fn texture_info(width: u32, height: u32, mc: Option<&Mcmeta>) -> Result<TexInfo> {
    if width < 1 || height < 1 || width > 4096 || height > 4096 * 4 { bail!("Ungültige Texturgröße ({width}×{height}). Die Breite darf höchstens 4096 Pixel betragen."); }
    let fw = mc.and_then(|m| m.width).unwrap_or(width);
    let fh = mc.and_then(|m| m.height).unwrap_or(width);
    if fw != width { bail!("Die .mcmeta nennt die Bildbreite {fw}, die Textur ist aber {width} px breit."); }
    if height <= fh { return Ok(TexInfo { width, height, frames: 1 }); }
    if height % fh != 0 { bail!("Ungültige Texturhöhe ({height} px). Eine Animation besteht aus Bildern von {width}×{fh} px untereinander: {fh}, {} … px hoch.", fh * 2); }
    let frames = height / fh;
    if frames > MAX_FRAMES { bail!("Zu viele Bilder ({frames}). Maximal {MAX_FRAMES}."); }
    if (width as u64) * (height as u64) > MAX_ANIM_PIXELS { bail!("Die Animation ist zu groß (zu viele Pixel insgesamt). Verkleinere die Bilder oder verwende weniger Bilder."); }
    Ok(TexInfo { width, height: fh, frames })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn molang_basics() {
        let e = compile_molang(&json!("-45+math.cos(q.life_time*200)*20"));
        assert!((e.eval(0.0) - (-25.0)).abs() < 1e-4);
        assert_eq!(compile_molang(&json!("q.is_swimming ? 1 : 2")).eval(1.0), 0.0); // nicht unterstützt: 0
        assert_eq!(compile_molang(&json!(" 12.5 ")).eval(0.0), 12.5);
        assert_eq!(compile_molang(&json!("1/0")).eval(0.0), 0.0);
        assert!((compile_molang(&json!("math.clamp(q.life_time*10, 0, 5) + math.min(2, 3)")).eval(1.0) - 7.0).abs() < 1e-5);
    }

    #[test]
    fn java_model_parses_and_splits_sides() {
        let m = parse_model(include_str!("../test-data/engel.json")).unwrap();
        let faces = build_faces(&m);
        assert!(faces.iter().any(|f| f.part == WPart::Left) && faces.iter().any(|f| f.part == WPart::Right));
        for f in &faces { for uv in f.uv { assert!((-0.01..=1.01).contains(&uv[0]) && (-0.01..=1.01).contains(&uv[1]), "{:?}", f.uv); } }
        assert!(parse_model("{\"elements\": []}").is_err());
        assert!(parse_model("kein json").is_err());
    }

    #[test]
    fn bedrock_reference_is_removed_and_offset_applied() {
        let m = parse_model(r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"texture_width":64,"texture_height":64},"bones":[
            {"name":"Player","pivot":[0,24,0],"cubes":[{"origin":[-4,12,-1],"size":[8,12,4],"uv":[16,16]},{"origin":[-4,24,-1],"size":[8,8,8],"uv":[0,0]}]},
            {"name":"wing_l","parent":"Player","pivot":[2,22,2],"cubes":[{"origin":[2,12,2],"size":[0,12,10],"uv":[0,0]}]}]}]}"#).unwrap();
        let WingModel::Bedrock { bones, reference, offset, .. } = &m else { panic!() };
        assert_eq!(reference, &vec!["Player".to_string()]);
        assert_eq!(*offset, [0.0, 0.0, 1.0]);
        assert_eq!(bones.len(), 1);
        assert!(bones[0].parent.is_none());
        assert_eq!(bones[0].pivot, [2.0, 22.0, 1.0]);
        assert_eq!(bones[0].cubes[0].origin, [2.0, 12.0, 1.0]);
        assert!(!build_faces(&m).is_empty());
    }

    #[test]
    fn keyframe_animation_loops_and_smooths() {
        let a = json!({"animations":{"main":{"loop":true,"animation_length":2.0,"bones":{"w":{"rotation":{
            "0.0":[0,0,0],"1.0":{"post":[0,40,0],"lerp_mode":"catmullrom"},"2.0":[0,0,0]}}}}}});
        let an = Animation::compile(&a).unwrap();
        let at = |t: f32| an.sample(t)["w"].rotation.unwrap()[1];
        assert!(at(0.0).abs() < 1e-4 && (at(1.0) - 40.0).abs() < 1e-3);
        assert!((at(2.5) - at(0.5)).abs() < 1e-3); // Schleife
        assert!(at(0.5) > 0.0 && at(0.5) < 40.0);
    }

    #[test]
    fn rig_moves_children_with_parent() {
        let m = parse_model(r#"{"minecraft:geometry":[{"description":{"texture_width":16,"texture_height":16},"bones":[
            {"name":"a","pivot":[0,24,0],"cubes":[{"origin":[0,20,0],"size":[2,2,2],"uv":[0,0]}]},
            {"name":"b","parent":"a","pivot":[4,24,0],"cubes":[{"origin":[4,20,0],"size":[2,2,2],"uv":[0,0]}]}]}]}"#).unwrap();
        let anim = json!({"animations":{"main":{"bones":{"a":{"rotation":[0,90,0]}}}}});
        let rig = Rig::new(&m, Some(&anim)).unwrap();
        let mats = rig.matrices(&M::ident(), 0.0);
        let moved = M::transform(&mats[1], bc([5.0, 21.0, 1.0]));
        let rest = bc([5.0, 21.0, 1.0]);
        assert!((moved[0] - rest[0]).abs() > 0.5 || (moved[2] - rest[2]).abs() > 0.5, "Kind folgt dem Elternknochen nicht");
        assert_eq!(rig.matrices(&M::ident(), 0.0).len(), 2);
    }

    #[test]
    fn textures() {
        assert_eq!(texture_info(256, 10240, None).unwrap(), TexInfo { width: 256, height: 256, frames: 40 });
        assert_eq!(texture_info(256, 256, None).unwrap().frames, 1);
        assert!(texture_info(256, 300, None).is_err());
        let mc = parse_mcmeta(r#"{"animation":{"frametime":2,"width":1024,"height":512}}"#).unwrap().unwrap();
        assert_eq!(mc.frame_ms, 100);
        assert_eq!(texture_info(1024, 512 * 4, Some(&mc)).unwrap().frames, 4);
        assert!(texture_info(5000, 100, None).is_err());
    }
}
