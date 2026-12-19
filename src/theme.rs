//! Farbthemen (1:1 aus src/theme.js) und Aussehen-Einstellungen (src/appearance.js).
use crate::paths;
use eframe::egui::Color32;
use serde::{Deserialize, Serialize};
use std::fs;

pub type Rgb = [u8; 3];

/// Farbe mit Deckkraft; Vormultiplikation im Gammaraum wie in CSS
/// (egui macht das bei from_rgba_unmultiplied im Linearraum, das wirkt viel zu hell).
pub fn with_alpha(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let f = a as f32 / 255.0;
    Color32::from_rgba_premultiplied((r as f32 * f).round() as u8, (g as f32 * f).round() as u8, (b as f32 * f).round() as u8, a)
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub glow1: Color32,
    pub glass: Color32,
    pub glass_rgb: Rgb,
    pub surface: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub muted: Color32,
    pub pill: Color32,
    pub sel: Color32,
    pub pill_hover: Color32,
    pub green: Color32,
    pub green_dark: Color32,
    pub green_hover: Color32,
    pub accent_text: Color32,
    pub err_text: Color32,
    pub red: Color32,
    pub ov: Rgb,
    pub fx_bg: Color32,
    pub fx_bg2: Color32,
    pub fx_rgb: Rgb,
    pub fx_hi: Rgb,
    pub glow_a: f32,
    pub light: bool,
}

impl Palette {
    /// Aufhellung (dunkle Themes: weiß, helles Theme: schwarz) mit Deckkraft `a` (0..1).
    pub fn ov(&self, a: f32) -> Color32 {
        with_alpha(self.ov[0], self.ov[1], self.ov[2], (a * 255.0) as u8)
    }
    pub fn line(&self) -> Color32 { self.ov(0.09) }
    /// Outline der Instanz-Karten: etwas dunkler und durchsichtiger als `line()`
    pub fn card_line(&self) -> Color32 {
        let d = |v: u8| (v as f32 * 0.78).round() as u8;
        with_alpha(d(self.ov[0]), d(self.ov[1]), d(self.ov[2]), (0.075 * 255.0) as u8)
    }
    pub fn card(&self) -> Color32 { self.ov(0.04) }
    /// Deckende Fläche der Seitenleiste (der Hintergrund soll dort nicht durchscheinen).
    pub fn solid_glass(&self) -> Color32 { c(self.glass_rgb) }
    /// Dunkle, leicht durchscheinende Fläche der News-Spalte.
    pub fn news_bg(&self) -> Color32 { with_alpha(self.glass_rgb[0], self.glass_rgb[1], self.glass_rgb[2], 222) }
}

fn hex(s: &str) -> Color32 {
    let n = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Rgb {
    let (s, l) = (s / 100.0, l / 100.0);
    let k = |n: f32| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f32| l - a * (-1.0f32).max((k(n) - 3.0).min((9.0 - k(n)).min(1.0)));
    [(f(0.0) * 255.0).round() as u8, (f(8.0) * 255.0).round() as u8, (f(4.0) * 255.0).round() as u8]
}
fn c(rgb: Rgb) -> Color32 { Color32::from_rgb(rgb[0], rgb[1], rgb[2]) }
fn hsl(h: f32, s: f32, l: f32) -> Color32 { c(hsl_to_rgb(h, s, l)) }

fn hex_to_hsl(x: &str) -> [f32; 3] {
    let t = x.trim_start_matches('#');
    let n = if t.len() == 6 { u32::from_str_radix(t, 16).unwrap_or(0x3c7bff) } else { 0x3c7bff };
    let (r, g, b) = (((n >> 16) & 255) as f32 / 255.0, ((n >> 8) & 255) as f32 / 255.0, (n & 255) as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    let mut h = 0.0;
    if d > 0.0 {
        h = if mx == r { ((g - b) / d) % 6.0 } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    }
    let h = ((h * 60.0).round() + 360.0) % 360.0;
    let l = (mx + mn) / 2.0;
    let s = if d > 0.0 { d / (1.0 - (2.0 * l - 1.0).abs()) } else { 0.0 };
    [h, (s * 100.0).round(), (l * 100.0).round()]
}

fn standard() -> Palette {
    Palette {
        bg: hex("#0C0F15"), glow1: hex("#1D2842"),
        glass: with_alpha(24, 28, 36, 209), glass_rgb: [24, 28, 36], surface: hex("#1B2029"),
        text: hex("#ECEEF2"), text2: hex("#C5CBD6"), muted: hex("#8B93A1"),
        pill: hex("#474B54"), sel: hex("#474B54"), pill_hover: hex("#5A5F6A"),
        green: hex("#2FA75A"), green_dark: hex("#1E6E3C"), green_hover: hex("#38BE69"),
        accent_text: hex("#5FD08A"), err_text: hex("#F08A98"), red: hex("#B3203F"),
        ov: [255, 255, 255], fx_bg: hex("#070A12"), fx_bg2: hex("#060911"), fx_rgb: [90, 150, 255], fx_hi: [230, 242, 255],
        glow_a: 0.34, light: false,
    }
}

fn black() -> Palette {
    Palette {
        bg: hex("#000000"), glow1: hex("#15171C"), glass: with_alpha(14, 15, 18, 217), glass_rgb: [14, 15, 18],
        surface: hex("#121316"), text: hex("#F1F2F4"), text2: hex("#C9CCD2"), muted: hex("#8A8E97"),
        pill: hex("#3A3C42"), sel: hex("#2B2D32"), pill_hover: hex("#4B4D54"),
        fx_bg: hex("#000000"), fx_bg2: hex("#030304"), fx_rgb: [190, 196, 208], fx_hi: [255, 255, 255], glow_a: 0.2, ..standard()
    }
}

fn light() -> Palette {
    Palette {
        bg: hex("#EEF1F6"), glow1: hex("#D6E1F6"), glass: with_alpha(255, 255, 255, 224), glass_rgb: [255, 255, 255],
        surface: hex("#FFFFFF"), text: hex("#171B24"), text2: hex("#39414F"), muted: hex("#5E6777"),
        pill: hex("#6A7385"), sel: hex("#D3DAE6"), pill_hover: hex("#565E70"), ov: [0, 0, 0],
        accent_text: hex("#1E8A4C"), err_text: hex("#B3203F"), fx_bg: hex("#E9EDF5"), fx_bg2: hex("#DDE3EF"),
        fx_rgb: [70, 110, 225], fx_hi: [40, 70, 170], glow_a: 0.2, light: true, ..standard()
    }
}

/// Dunkles Theme in einer Farbe: h = Farbton, acc = Akzent als [h, s, l]
fn tinted(h: f32, acc: Option<[f32; 3]>) -> Palette {
    let [ah, as_, al] = acc.unwrap_or([h, 58.0, 40.0]);
    let g = hsl_to_rgb(h, 28.0, 12.0);
    Palette {
        bg: hsl(h, 34.0, 8.0), glow1: hsl(h, 50.0, 22.0),
        glass: with_alpha(g[0], g[1], g[2], 209), glass_rgb: g, surface: hsl(h, 26.0, 13.0),
        text: hsl(h, 20.0, 94.0), text2: hsl(h, 14.0, 80.0), muted: hsl(h, 10.0, 60.0),
        pill: hsl(h, 14.0, 28.0), sel: hsl(h, 22.0, 26.0), pill_hover: hsl(h, 14.0, 36.0),
        green: hsl(ah, as_, al), green_dark: hsl(ah, as_, (al - 14.0).max(14.0)),
        green_hover: hsl(ah, as_, (al + 8.0).min(70.0)), accent_text: hsl(ah, as_.max(55.0), 68.0),
        fx_bg: hsl(h, 35.0, 4.0), fx_bg2: hsl(h, 35.0, 3.0), fx_rgb: hsl_to_rgb(ah, 100.0, 68.0), fx_hi: hsl_to_rgb(ah, 100.0, 92.0),
        ..standard()
    }
}

pub const COLORS: &[(&str, &str, f32)] = &[
    ("blue", "Blau", 218.0), ("green", "Grün", 142.0), ("red", "Rot", 355.0), ("purple", "Lila", 268.0),
    ("orange", "Orange", 26.0), ("pink", "Rosa", 325.0), ("teal", "Türkis", 176.0), ("yellow", "Gelb", 48.0),
];

/// Alle Themes in der Reihenfolge der Auswahl: (id, Name)
pub fn presets() -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("standard", "Standard"), ("black", "Schwarz"), ("light", "Hell")];
    v.extend(COLORS.iter().map(|(id, n, _)| (*id, *n)));
    v
}

pub fn palette(id: &str, custom: &str) -> Palette {
    match id {
        "black" => black(),
        "light" => light(),
        "custom" => {
            let [h, s, l] = hex_to_hsl(custom);
            tinted(h, Some([h, s.max(35.0), l.min(55.0).max(32.0)]))
        }
        _ => COLORS.iter().find(|x| x.0 == id).map(|x| tinted(x.2, None)).unwrap_or_else(standard),
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub bg: String,
    pub skin_render: bool,
    pub skin_anim: bool,
    pub theme: String,
    pub accent: String,
    /// "pixel" (Standard), "modern" (Inter) oder "minecraft" (Monocraft)
    pub font: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { bg: "stars".into(), skin_render: false, skin_anim: true, theme: "standard".into(), accent: "#3C7BFF".into(), font: "pixel".into() }
    }
}

impl Prefs {
    pub fn load() -> Self {
        fs::read(paths::user_data().join("appearance.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = fs::create_dir_all(paths::user_data());
        if let Ok(b) = serde_json::to_vec_pretty(self) { let _ = fs::write(paths::user_data().join("appearance.json"), b); }
    }
    pub fn palette(&self) -> Palette { palette(&self.theme, &self.accent) }
}
