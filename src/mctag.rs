//! Namensschild im Minecraft-Stil: weiße Pixel-Schrift auf halbdurchsichtigem schwarzem Kasten.
//! Wird als kleine Textur (1 Bildpunkt = 1 Schrift-Pixel) erzeugt und von skin3d als Fläche über dem Kopf
//! mitgedreht; die Textur wird ohne Glättung gezeichnet, damit die Pixel scharf bleiben.
use crate::mcfont::{BASE, BOLT, GLYPHS, ROWS};
use crate::skin3d::{next_id, Img};

/// Größe eines Schrift-Pixels in Modelleinheiten (1 Einheit = 1 Pixel der Skin-Textur)
pub const UNIT: f32 = 0.36;
/// Deckkraft des schwarzen Kastens (0–255); Minecraft nimmt 25 %, auf dem dunklen Launcher-Hintergrund darf es etwas mehr sein
const BG_ALPHA: u8 = 120;
const PAD_X: usize = 2;
const PAD_Y: usize = 1;
/// Zeilen der Schrift: Oberkante der Großbuchstaben bis Unterlänge
const TOP_ROW: usize = BASE - 7;
const BOTTOM_ROW: usize = BASE;

pub struct Tag {
    pub id: u64,
    pub img: Img,
    /// Breite und Höhe in Modelleinheiten
    pub units: (f32, f32),
}

impl Tag {
    /// `bolt` = Blitz-Symbol vor dem Namen
    pub fn new(text: &str, bolt: bool) -> Tag {
        let mut seq: Vec<(usize, [u16; ROWS], usize)> = Vec::new(); // (Breite, Zeilen, Abstand danach)
        if bolt { seq.push((BOLT.0 as usize, BOLT.1, 3)); }
        for c in text.chars() {
            let code = c as u32;
            let g = &GLYPHS[if (0x20..=0xFF).contains(&code) && GLYPHS[(code - 0x20) as usize].0 > 0 { code - 0x20 } else { 0x3F - 0x20 } as usize];
            seq.push((g.0 as usize, g.1, 1));
        }
        let text_w: usize = seq.iter().map(|(w, _, gap)| w + gap).sum::<usize>().saturating_sub(1).max(1);
        // Zeilen: normal Großbuchstaben bis Unterlänge; Akzente über Großbuchstaben holen die Oberkante nach oben
        let top = seq.iter().flat_map(|(_, rows, _)| rows.iter().enumerate()).filter(|(_, r)| **r != 0).map(|(i, _)| i).min().unwrap_or(TOP_ROW).min(TOP_ROW);
        let (w, h) = (text_w + 2 * PAD_X, BOTTOM_ROW - top + 1 + 2 * PAD_Y);
        let mut px = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h { px.extend_from_slice(&[0, 0, 0, BG_ALPHA]); }
        let mut x = PAD_X;
        for (gw, rows, gap) in &seq {
            for (ri, bits) in rows.iter().enumerate() {
                if ri < top || ri > BOTTOM_ROW { continue; }
                for cx in 0..*gw {
                    if bits >> cx & 1 == 1 {
                        let i = ((ri - top + PAD_Y) * w + x + cx) * 4;
                        px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
            x += gw + gap;
        }
        Tag { id: next_id(), img: Img { w, h, px }, units: (w as f32 * UNIT, h as f32 * UNIT) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(t: &Tag) -> usize { t.img.px.chunks(4).filter(|p| p[0] == 255).count() }

    #[test]
    fn breite_waechst_mit_dem_namen() {
        let a = Tag::new("Jan", false);
        let b = Tag::new("Craft3rJan", false);
        assert!(b.img.w > a.img.w && b.img.h == a.img.h);
        assert!(white(&b) > white(&a) && white(&a) > 10);
    }

    #[test]
    fn blitz_macht_das_schild_breiter() {
        assert!(Tag::new("Jan", true).img.w > Tag::new("Jan", false).img.w);
    }

    #[test]
    fn unbekannte_zeichen_und_leere_namen_sind_harmlos() {
        for s in ["", "日本語", "Ünï ©"] { let t = Tag::new(s, true); assert!(t.img.w >= 5 && t.img.px.len() == t.img.w * t.img.h * 4); }
    }

    /// Zum Ansehen: schreibt das Schild vergrößert nach /tmp/frames/tag.png (cargo test dump_tag -- --ignored)
    #[test]
    #[ignore]
    fn dump_tag() {
        std::fs::create_dir_all("/tmp/frames").unwrap();
        let t = Tag::new("Craft3rJan", true);
        let k = 12u32;
        let mut im = image::RgbaImage::from_pixel(t.img.w as u32 * k, t.img.h as u32 * k, image::Rgba([40, 60, 110, 255]));
        for y in 0..t.img.h { for x in 0..t.img.w {
            let p = &t.img.px[(y * t.img.w + x) * 4..][..4];
            let a = p[3] as f32 / 255.0;
            for dy in 0..k { for dx in 0..k { let d = im.get_pixel_mut(x as u32 * k + dx, y as u32 * k + dy); for c in 0..3 { d[c] = (p[c] as f32 * a + d[c] as f32 * (1.0 - a)) as u8; } } }
        } }
        im.save("/tmp/frames/tag.png").unwrap();
    }
}
