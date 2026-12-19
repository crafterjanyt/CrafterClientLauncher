//! Namensschild im Minecraft-Stil: weiße Pixel-Schrift auf halbdurchsichtigem schwarzem Kasten.
//! Wird als kleine Textur (1 Bildpunkt = 1 Schrift-Pixel) erzeugt und von skin3d als Fläche über dem Kopf
//! mitgedreht; die Textur wird ohne Glättung gezeichnet, damit die Pixel scharf bleiben.
use crate::mcfont::{BASE, GLYPHS, ROWS};
use crate::skin3d::{next_id, Img};

/// Größe eines Schrift-Pixels in Modelleinheiten (1 Einheit = 1 Pixel der Skin-Textur)
pub const UNIT: f32 = 0.30;
/// Deckkraft des schwarzen Kastens (0–255); Minecraft nimmt 25 %, auf dem dunklen Launcher-Hintergrund darf es etwas mehr sein
const BG_ALPHA: u8 = 120;
const PAD_X: usize = 2;
const PAD_Y: usize = 1;
/// Zeilen der Schrift: Oberkante der Großbuchstaben bis Unterlänge
const TOP_ROW: usize = BASE - 7;
const BOTTOM_ROW: usize = BASE;

/// Texel pro Schrift-Pixel: Die Schrift wird in K×K-Blöcken gezeichnet (bleibt scharf), das Logo hat dadurch mehr Auflösung
const K: usize = 3;
/// Höhe des Logos in Schrift-Pixeln (Oberkante des Großbuchstabens − 1 bis Unterlänge)
const LOGO_PX: usize = 9;
/// Abstand zwischen Logo und Name in Schrift-Pixeln
const LOGO_GAP: usize = 2;

/// Das Logo des Launchers, auf `h` Texel Höhe verkleinert (ohne leeren Rand, Seitenverhältnis bleibt)
fn logo_image(h: usize) -> Option<image::RgbaImage> {
    use image::imageops::{crop_imm, resize, FilterType};
    let src = image::load_from_memory(include_bytes!("../assets/logo.png")).ok()?.to_rgba8();
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in src.enumerate_pixels() { if p[3] > 8 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); } }
    if x0 > x1 || y0 > y1 { return None; }
    let mut c = crop_imm(&src, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image();
    // vormultiplizieren, damit beim Verkleinern keine hellen/dunklen Ränder entstehen
    for p in c.pixels_mut() { let a = p[3] as u32; for i in 0..3 { p[i] = ((p[i] as u32 * a + 127) / 255) as u8; } }
    let w = ((c.width() as f32 / c.height() as f32) * h as f32).round().max(1.0) as u32;
    let mut r = resize(&c, w, h as u32, FilterType::Lanczos3);
    for p in r.pixels_mut() { let a = p[3] as u32; for i in 0..3 { p[i] = if a == 0 { 0 } else { ((p[i] as u32 * 255 / a).min(255)) as u8 }; } }
    Some(r)
}

pub struct Tag {
    pub id: u64,
    pub img: Img,
    /// Breite und Höhe in Modelleinheiten
    pub units: (f32, f32),
}

impl Tag {
    /// `logo` = kleines Logo vor dem Namen
    pub fn new(text: &str, logo: bool) -> Tag {
        let mut seq: Vec<(usize, [u16; ROWS], usize)> = Vec::new(); // (Breite, Zeilen, Abstand danach)
        for c in text.chars() {
            let code = c as u32;
            let g = &GLYPHS[if (0x20..=0xFF).contains(&code) && GLYPHS[(code - 0x20) as usize].0 > 0 { code - 0x20 } else { 0x3F - 0x20 } as usize];
            seq.push((g.0 as usize, g.1, 1));
        }
        let logo_img = if logo { logo_image(LOGO_PX * K) } else { None };
        let logo_w = logo_img.as_ref().map(|i| i.width() as usize + LOGO_GAP * K).unwrap_or(0); // in Texeln
        let text_w: usize = seq.iter().map(|(w, _, gap)| w + gap).sum::<usize>().saturating_sub(1).max(1);
        // Zeilen: normal Großbuchstaben bis Unterlänge; Akzente über Großbuchstaben bzw. das Logo holen die Oberkante nach oben
        let mut top = seq.iter().flat_map(|(_, rows, _)| rows.iter().enumerate()).filter(|(_, r)| **r != 0).map(|(i, _)| i).min().unwrap_or(TOP_ROW).min(TOP_ROW);
        if logo_img.is_some() { top = top.min(BOTTOM_ROW + 1 - LOGO_PX); }
        let rows_fp = BOTTOM_ROW - top + 1 + 2 * PAD_Y;
        let (w, h) = (2 * PAD_X * K + logo_w + text_w * K, rows_fp * K);
        let mut px = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h { px.extend_from_slice(&[0, 0, 0, BG_ALPHA]); }
        if let Some(l) = &logo_img {
            let (x0, y0) = (PAD_X * K, (PAD_Y + BOTTOM_ROW + 1 - LOGO_PX - top) * K);
            for (lx, ly, p) in l.enumerate_pixels() {
                let la = p[3] as f32 / 255.0;
                if la <= 0.0 { continue; }
                let i = ((y0 + ly as usize) * w + x0 + lx as usize) * 4;
                let ba = BG_ALPHA as f32 / 255.0;
                let oa = la + ba * (1.0 - la); // Logo über dem schwarzen Kasten
                for c in 0..3 { px[i + c] = (p[c] as f32 * la / oa).round().min(255.0) as u8; }
                px[i + 3] = (oa * 255.0).round() as u8;
            }
        }
        let x_text = PAD_X * K + logo_w;
        let mut x = 0;
        for (gw, rows, gap) in &seq {
            for (ri, bits) in rows.iter().enumerate() {
                if ri < top || ri > BOTTOM_ROW { continue; }
                for cx in 0..*gw {
                    if bits >> cx & 1 == 0 { continue; }
                    for dy in 0..K { for dx in 0..K {
                        let i = (((ri - top + PAD_Y) * K + dy) * w + x_text + (x + cx) * K + dx) * 4;
                        px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    } }
                }
            }
            x += gw + gap;
        }
        Tag { id: next_id(), img: Img { w, h, px }, units: (w as f32 / K as f32 * UNIT, rows_fp as f32 * UNIT) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(t: &Tag) -> usize { t.img.px.chunks(4).filter(|p| p[0] == 255 && p[3] == 255).count() }

    #[test]
    fn breite_waechst_mit_dem_namen() {
        let a = Tag::new("Jan", false);
        let b = Tag::new("Craft3rJan", false);
        assert!(b.img.w > a.img.w && b.img.h == a.img.h);
        assert!(white(&b) > white(&a) && white(&a) > 10);
    }

    #[test]
    fn logo_macht_das_schild_breiter() {
        assert!(Tag::new("Jan", true).img.w > Tag::new("Jan", false).img.w);
    }

    #[test]
    fn unbekannte_zeichen_und_leere_namen_sind_harmlos() {
        for s in ["", "日本語", "Ünï ©"] { let t = Tag::new(s, true); assert!(t.img.w >= 5 * K && t.img.px.len() == t.img.w * t.img.h * 4); }
    }

    /// Zum Ansehen: schreibt das Schild vergrößert nach /tmp/frames/tag.png (cargo test dump_tag -- --ignored)
    #[test]
    #[ignore]
    fn dump_tag() {
        std::fs::create_dir_all("/tmp/frames").unwrap();
        let t = Tag::new("Craft3rJan", true);
        let k = 4u32;
        let mut im = image::RgbaImage::from_pixel(t.img.w as u32 * k, t.img.h as u32 * k, image::Rgba([40, 60, 110, 255]));
        for y in 0..t.img.h { for x in 0..t.img.w {
            let p = &t.img.px[(y * t.img.w + x) * 4..][..4];
            let a = p[3] as f32 / 255.0;
            for dy in 0..k { for dx in 0..k { let d = im.get_pixel_mut(x as u32 * k + dx, y as u32 * k + dy); for c in 0..3 { d[c] = (p[c] as f32 * a + d[c] as f32 * (1.0 - a)) as u8; } } }
        } }
        im.save("/tmp/frames/tag.png").unwrap();
    }
}
