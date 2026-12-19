//! Oberfläche (egui) im Look des Electron-Launchers.
use crate::accounts::{Account, AccountStore, Data as AccData};
use crate::capes::CapeStore;
use crate::skinsearch::{Found, SkinSearch};
use crate::skinserver::SkinServer;
use crate::skinstore::SkinStore;
use crate::fx::Fx;
use crate::instances::{Instance, InstanceStore};
use crate::launch::{launch_game, Auth, LaunchReq};
use crate::msauth::{self, Method, Profile};
use crate::tokens::TokenVault;
use crate::news::NewsItem;
use crate::settings::Settings;
use crate::theme::{self, Palette, Prefs};
use crate::ui::{self, body, display, display_bold, Icon};
use crate::{config, mojang, news, paths, updater};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Layout, Pos2, Rect, RichText, Rounding, Sense, Stroke, TextureHandle, TextureOptions, ViewportCommand,
};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "skins_ui.rs"]
mod skins_ui;
#[path = "cosmetics_ui.rs"]
mod cosmetics_ui;
#[path = "wings_ui.rs"]
mod wings_ui;
#[path = "detail_ui.rs"]
mod detail_ui;
#[path = "quick_ui.rs"]
mod quick_ui;
#[path = "hub_ui.rs"]
mod hub_ui;
use detail_ui::Detail;
use hub_ui::{Browse, ImgCache};
use crate::modhub;
use crate::content::Kind;
use cosmetics_ui::CosState;
use quick_ui::RecentItem;
use skins_ui::SkinsState;

/// Vorbereiten läuft bewusst nacheinander (Warteschlange), wie im Electron-Launcher.
static LAUNCH_QUEUE: Mutex<()> = Mutex::new(());

enum Msg {
    Progress { id: String, percent: u32, text: String },
    Started { id: String },
    Failed { id: String, error: String },
    Exited { id: String, played_ms: u64 },
    News(Option<Vec<NewsItem>>),
    Update(updater::Event),
    /// "Update All" bei den Mods einer Instanz: Statustext / Ergebnis
    ModUpdateProgress(String, String),
    ModUpdateDone(String, Result<modhub::UpdateReport, String>),
    McVersions(Vec<String>),
    NewsImage(usize, Vec<u8>),
    /// Ok(Name) | Err("") = abgebrochen | Err(Text) = Fehler
    LoginDone(u64, Result<String, String>),
    AccountsChanged,
    SetPlayerName(String),
    Warn(String),
    SkinFound(String, Result<Found, String>),
    SkinSuggested(Vec<String>),
    SkinsChanged,
    CapesChanged,
    CosmeticsChanged,
    MosaicPage { req: u64, append: bool, res: Result<crate::mosaicary::Page, String> },
    MosaicTags(Result<Vec<(String, u64)>, String>),
    MosaicPic(String, Result<Vec<u8>, String>),
    Img(String, Option<(usize, usize, Vec<u8>)>),
    /// Quick Start: zuletzt gespielte Welten und Server
    Recent(Vec<RecentItem>),
    /// Ergebnis eines Server-Pings: (Spieler, Plätze) oder None = nicht erreichbar
    Ping(String, Option<(u32, u32)>),
    DetailLocal { inst: String, infos: Vec<(String, String, String, Vec<String>, Option<String>)> },
    DetailMeta { inst: String, metas: Vec<(String, modhub::Meta)> },
    MrSearch { req: u64, res: Result<modhub::SearchRes, String> },
    MrOwners(Vec<(String, (String, Option<String>))>),
    MrProject { pid: String, res: Result<modhub::Project, String> },
    MrVersions { pid: String, res: Result<Vec<modhub::Ver>, String> },
    MrInstalled { pid: String, ty: modhub::PType, world_name: Option<String>, res: Result<Vec<String>, String> },
    MosaicPng { skin: crate::mosaicary::MSkin, select: bool, res: Result<Vec<u8>, String> },
}

/// Läuft gerade eine Anmeldung? (Anzeige „Verarbeitung …“ rechts oben)
struct LoginUi { cancel: Arc<AtomicBool> }

enum AccAct { Switch(String), Add, Resync, Logout }

#[derive(Clone, Copy, PartialEq)]
enum Tab { Play, Instances, Skins, Cosmetics, Settings }

#[derive(Clone, Copy, PartialEq)]
enum Sec { Look, Online, Ram, Client, Folder, Update }

#[derive(Clone, Copy, PartialEq)]
enum Sort { Name, Last, Time, Created, Version }

#[derive(Default, Clone)]
struct LaunchState { percent: u32, text: String, error: Option<String> }

enum Dialog {
    NewInstance,
    Rename(String, String),
    NewGroup(String),
    RenameGroup(String, String),
    DeleteInstance(String),
    DeleteContent(Kind, String, String),
    DeleteWorld(String, String),
    PickGroup(String),
    PickWorld(modhub::Hit, Vec<(String, String)>, usize),
}

pub struct App {
    pal: Palette,
    prefs: Prefs,
    theme_key: String,
    fx: Fx,
    logo_src: Option<image::RgbaImage>,
    logo_cache: std::cell::RefCell<HashMap<u32, TextureHandle>>,
    fabric_tex: std::cell::RefCell<Option<TextureHandle>>,
    tab: Tab,
    sec: Sec,
    settings: Settings,
    store: InstanceStore,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    starting: HashMap<String, LaunchState>,
    running: HashSet<String>,
    /// Discord-Anzeige („Spielt CrafterClient“) mit Zeitnehmern für Launcher und Instanzen
    presence: crate::discord::PresenceTracker,
    news: Option<Vec<NewsItem>>,
    news_tex: HashMap<usize, TextureHandle>,
    toast: Option<(String, bool, Instant)>,
    /// Auto-Updater: Prüfung läuft / wurde manuell gestartet / heruntergeladener Installer wartet
    update_busy: bool,
    update_manual: bool,
    pending_update: Option<(std::path::PathBuf, String)>,
    update_notified: bool,
    /// Antwort auf „Update installieren?“: None = noch nicht gefragt, Some(false) = „Später“
    update_choice: Option<bool>,
    /// läuft gerade "Update All" für die Mods einer Instanz? (Instanz-ID, Statustext)
    mod_update: Option<(String, String)>,
    /// Ergebnis von „Update All“ (Text, Fehler?, Zeitpunkt) – wird als Hinweis rechts oben gezeigt
    mod_update_done: Option<(String, bool, Instant)>,
    search: String,
    sort: Sort,
    group_filter: u8,
    collapsed: HashSet<String>,
    dialog: Option<Dialog>,
    new_mc: String,
    mc_versions: Vec<String>,
    mc_loading: bool,
    ng_sel: Vec<String>,
    ng_q: String,
    dlg_first: bool,
    new_client: bool,
    new_name: String,
    detail: Option<Detail>,
    browse: Option<Browse>,
    imgs: std::cell::RefCell<ImgCache>,
    req_seq: u64,
    quick_world: Option<String>,
    quick_server: Option<String>,
    recent: Vec<RecentItem>,
    recent_loading: bool,
    recent_at: Option<Instant>,
    quick_open: bool,
    pings: HashMap<String, (Option<(u32, u32)>, Instant)>,
    pinging: HashSet<String>,
    accounts: AccountStore,
    vault: TokenVault,
    acc: AccData,
    account_tex: HashMap<String, TextureHandle>,
    login: Option<LoginUi>,
    login_id: u64,
    last_time: f64,
    settings_h: f32,
    settings_saved: Settings,
    bg_prev: Vec<(&'static str, Fx)>,
    skin_store: SkinStore,
    cape_store: CapeStore,
    cape_lib: crate::cosmetics::CapeLibrary,
    wing_store: crate::wings::WingStore,
    cos: CosState,
    skin_search: SkinSearch,
    skins: SkinsState,
    skin_server: Arc<Mutex<Option<SkinServer>>>,
}

fn open_path(p: &std::path::Path) {
    let _ = std::fs::create_dir_all(p);
    let prog = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(prog).arg(p).spawn();
}

fn fmt_playtime(ms: u64) -> String {
    if ms == 0 { return "Noch nicht gespielt".into(); }
    let m = ms / 60_000;
    if m == 0 { "Spielzeit: < 1 Min.".into() }
    else if m < 60 { format!("Spielzeit: {m} Min.") }
    else { format!("Spielzeit: {} Std. {} Min.", m / 60, m % 60) }
}

fn decode(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), TextureOptions::LINEAR))
}

/// Logo als Quelle mit vormultiplizierter Deckkraft (sonst entstehen beim Verkleinern dunkle Ränder).
fn load_logo() -> Option<image::RgbaImage> {
    let mut img = image::load_from_memory(include_bytes!("../assets/logo.png")).ok()?.to_rgba8();
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        for c in 0..3 { p[c] = ((p[c] as u32 * a + 127) / 255) as u8; }
    }
    Some(img)
}

/// Gesicht (inkl. Hut-Ebene) aus einem Skin als kleine Textur.
fn face_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let s = img.width() / 64;
    if s == 0 || img.height() < 16 * s { return None; }
    let (w, h) = (8 * s, 8 * s);
    let mut out = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut p = *img.get_pixel(8 * s + x, 8 * s + y);
            let o = *img.get_pixel(40 * s + x, 8 * s + y);
            if o[3] > 0 { p = o; }
            p[3] = 255;
            out.put_pixel(x, y, p);
        }
    }
    Some(ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], out.as_raw()), TextureOptions::NEAREST))
}

/// Schrift setzen: "pixel" (Jersey/Silkscreen), "modern" (Inter) oder "minecraft" (Monocraft).
fn setup_fonts(ctx: &egui::Context, font: &str) {
    let kind = ui::font_kind(font);
    ui::FONT_KIND.store(kind, Ordering::Relaxed);
    let mut f = FontDefinitions::default();
    for (k, b) in [
        ("inter", &include_bytes!("../assets/fonts/inter-regular.otf")[..]),
        ("inter-bold", &include_bytes!("../assets/fonts/inter-bold.otf")[..]),
        ("jersey", &include_bytes!("../assets/fonts/jersey-10-400.ttf")[..]),
        ("silk", &include_bytes!("../assets/fonts/silkscreen-400.ttf")[..]),
        ("silk-bold", &include_bytes!("../assets/fonts/silkscreen-700.ttf")[..]),
        ("mc", &include_bytes!("../assets/fonts/monocraft-regular.ttf")[..]),
        ("mc-bold", &include_bytes!("../assets/fonts/monocraft-bold.ttf")[..]),
    ] { f.font_data.insert(k.into(), FontData::from_static(b)); }
    let (main, d, db) = match kind { 1 => ("inter", "inter-bold", "inter-bold"), 2 => ("mc", "mc", "mc-bold"), _ => ("jersey", "silk", "silk-bold") };
    f.families.entry(FontFamily::Proportional).or_default().insert(0, main.into());
    let fallback = f.families[&FontFamily::Proportional].clone();
    let mut disp = vec![d.to_string()]; disp.extend(fallback.iter().filter(|n| *n != main).cloned());
    let mut disp_b = vec![db.to_string()]; disp_b.extend(fallback.iter().filter(|n| *n != main).cloned());
    // feste Familien für die Vorschau in den Einstellungen
    for (name, font) in [("modern", "inter"), ("modern-bold", "inter-bold"), ("pixel", "jersey"), ("pixel-bold", "silk-bold"), ("minecraft", "mc"), ("minecraft-bold", "mc-bold")] {
        f.families.insert(FontFamily::Name(name.into()), vec![font.to_string()]);
    }
    f.families.insert(FontFamily::Name("display".into()), disp);
    f.families.insert(FontFamily::Name("display-bold".into()), disp_b);
    ctx.set_fonts(f);
    ctx.style_mut(|s| {
        use egui::TextStyle::*;
        s.text_styles = [
            (Heading, body(30.0)), (Body, body(20.0)), (Button, body(20.0)), (Small, body(15.0)),
            (Monospace, FontId::monospace(16.0)),
        ].into();
        s.spacing.item_spacing = vec2(10.0, 8.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.foreground_color = false;
    });
}

fn apply_visuals(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0_f32, p.line());
    v.window_rounding = Rounding::same(12.0);
    v.extreme_bg_color = if p.light { Color32::WHITE } else { Color32::from_black_alpha(90) };
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.green;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    for (w, fill) in [(&mut v.widgets.inactive, p.pill), (&mut v.widgets.hovered, p.pill_hover), (&mut v.widgets.active, p.pill_hover)] {
        w.weak_bg_fill = fill; w.bg_fill = fill; w.rounding = Rounding::same(8.0);
        w.fg_stroke = Stroke::new(1.0_f32, if p.light { Color32::WHITE } else { p.text });
        w.bg_stroke = Stroke::new(1.0_f32, p.line());
    }
    ctx.set_visuals(v);
}

/// Liefert (Zugang, Warnung). Bei einer Warnung startet Minecraft offline.
fn online_auth(accounts: &AccountStore, vault: &TokenVault, progress: &dyn Fn(u32, String), tx: &Sender<Msg>) -> (Option<Auth>, Option<String>) {
    let Some(acc) = accounts.read().active_account().cloned() else { return (None, None) }; // kein Konto: normaler Offline-Start
    let Some(rt) = vault.get(&acc.uuid) else {
        return (None, Some(if vault.available() {
            format!("Für „{}“ ist keine Online-Anmeldung gespeichert. Melde dich im Konto-Menü einmal neu an, um Online-Servern beizutreten.", acc.name)
        } else { "Die Anmeldedaten können auf diesem PC nicht sicher gespeichert werden, deshalb ist kein Online-Spiel möglich.".into() }));
    };
    progress(1, "Bei Microsoft anmelden …".into());
    match msauth::refresh_session(&rt) {
        Ok(s) => {
            vault.set(&acc.uuid, &s.refresh_token);
            if s.profile.name != acc.name {
                accounts.update(&acc.uuid, Some(&s.profile.name), None);
                let _ = tx.send(Msg::SetPlayerName(s.profile.name.clone()));
            }
            (Some(Auth { name: s.profile.name, uuid: s.profile.uuid, token: s.mc_token }), None)
        }
        Err(e) if e.downcast_ref::<msauth::Expired>().is_some() => {
            vault.delete(&acc.uuid);
            (None, Some(format!("Die Microsoft-Anmeldung von „{}“ ist abgelaufen. Melde dich im Konto-Menü neu an, um Online-Servern beizutreten.", acc.name)))
        }
        Err(e) => (None, Some(format!("Online-Anmeldung nicht möglich ({e:#})."))),
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let prefs = Prefs::load();
        setup_fonts(&cc.egui_ctx, &prefs.font);
        let pal = prefs.palette();
        apply_visuals(&cc.egui_ctx, &pal);
        let logo_src = load_logo();

        let (tx, rx) = channel();
        let (ctx, t) = (cc.egui_ctx.clone(), tx.clone());
        std::thread::spawn(move || {
            let n = news::fetch();
            let imgs: Vec<(usize, String)> = n.iter().flatten().enumerate().filter(|(_, x)| !x.image.is_empty()).map(|(i, x)| (i, x.image.clone())).collect();
            let _ = t.send(Msg::News(n));
            ctx.request_repaint();
            for (i, url) in imgs {
                if let Some(b) = news::fetch_image(&url) { let _ = t.send(Msg::NewsImage(i, b)); ctx.request_repaint(); }
            }
        });

        let store = InstanceStore::new(paths::instances_file(), paths::game_dir().join("instances"), config::MC_VERSION);
        let mut app = Self {
            theme_key: format!("{}|{}", prefs.theme, prefs.accent), pal, prefs, fx: Fx::new(), logo_src, logo_cache: Default::default(), fabric_tex: Default::default(),
            tab: Tab::Play, sec: Sec::Look, settings: Settings::load(), store, tx, rx,
            starting: HashMap::new(), running: HashSet::new(), presence: crate::discord::PresenceTracker::new(config::DISCORD_CLIENT_ID, config::DISCORD_LOGO_KEY), news: None, news_tex: HashMap::new(), toast: None,
            update_busy: false, update_manual: false, pending_update: None, update_notified: false, update_choice: None, mod_update: None, mod_update_done: None,
            search: String::new(), sort: Sort::Name, group_filter: 0, collapsed: HashSet::new(), dialog: None,
            new_mc: config::MC_VERSION.into(), mc_versions: vec![], mc_loading: false, ng_sel: vec![], ng_q: String::new(), dlg_first: false, new_client: true, new_name: String::new(), detail: None, browse: None, imgs: Default::default(), req_seq: 0, quick_world: None,
            quick_server: None, recent: vec![], recent_loading: false, recent_at: None, quick_open: true, pings: HashMap::new(), pinging: HashSet::new(),
            accounts: AccountStore::new(paths::account_file(), paths::account_skins_dir()),
            vault: TokenVault::new(paths::tokens_file()),
            acc: AccData::default(), account_tex: HashMap::new(), login: None, login_id: 0, last_time: 0.0, settings_h: 0.0, settings_saved: Settings::load(),
            bg_prev: vec![("default", Fx::preview("default")), ("stars", Fx::preview("stars")), ("matrix", Fx::preview("matrix")), ("grid", Fx::preview("grid"))],
            skin_store: SkinStore::new(paths::game_dir().join("skins")),
            cape_store: CapeStore::new(paths::user_data().join("account-capes")),
            cape_lib: crate::cosmetics::CapeLibrary::new(paths::game_dir().join("cosmetics")),
            wing_store: crate::wings::WingStore::new(paths::game_dir().join("cosmetics")),
            cos: CosState::new(),
            skin_search: SkinSearch::new(paths::game_dir().join(".internal").join("skin-search")),
            skins: SkinsState::new(), skin_server: Arc::new(Mutex::new(None)),
        };
        app.presence.start(); // Solange der Launcher offen ist, zeigt Discord „CrafterClient“ mit Zeitnehmer
        app.reload_accounts(&cc.egui_ctx);
        app.refresh_skins(&cc.egui_ctx);
        app.refresh_cosmetics(&cc.egui_ctx);
        app.sync_official_bg(&cc.egui_ctx);
        // Beim Start nach einer neuen Version suchen (nicht in Debug-Builds, sonst würde sich die Entwicklerversion überschreiben)
        if app.settings.auto_update && !cfg!(debug_assertions) { app.start_update_check(&cc.egui_ctx, false); }
        app
    }

    /// Zeichnet das Logo scharf: Es wird auf die genaue Pixelgröße verkleinert (Lanczos, vormultipliziert)
    /// und pixelgenau platziert. Direkt verkleinerte Texturen sehen ausgefranst aus.
    fn draw_logo(&self, painter: &egui::Painter, rect: Rect, tint: Color32) {
        use image::imageops::FilterType;
        let Some(src) = &self.logo_src else { return };
        let ctx = painter.ctx();
        let ppp = ctx.pixels_per_point();
        let px = (rect.width().min(rect.height()) * ppp).round().max(8.0) as u32;
        let size = px as f32 / ppp;
        let c = rect.center();
        let min = pos2(((c.x - size / 2.0) * ppp).round() / ppp, ((c.y - size / 2.0) * ppp).round() / ppp);
        let mut cache = self.logo_cache.borrow_mut();
        let tex = cache.entry(px).or_insert_with(|| {
            let mut img = image::imageops::resize(src, px, px, FilterType::Lanczos3);
            for p in img.pixels_mut() { let a = p[3]; for i in 0..3 { p[i] = p[i].min(a); } } // Überschwinger abfangen
            ctx.load_texture(format!("logo-{px}"), egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], img.as_raw()), TextureOptions::LINEAR)
        });
        painter.image(tex.id(), Rect::from_min_size(min, vec2(size, size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }

    /// Fabric-Logo (Pixel-Art, deshalb ohne Glättung), im Rechteck zentriert und mit Seitenverhältnis
    fn draw_fabric(&self, painter: &egui::Painter, rect: Rect) {
        let ctx = painter.ctx();
        let mut slot = self.fabric_tex.borrow_mut();
        if slot.is_none() {
            if let Ok(img) = image::load_from_memory(include_bytes!("../assets/fabric.png")) {
                let img = img.to_rgba8();
                let size = [img.width() as usize, img.height() as usize];
                *slot = Some(ctx.load_texture("fabric-logo", egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), TextureOptions::NEAREST));
            }
        }
        let Some(tex) = slot.as_ref() else { return };
        let [tw, th] = tex.size();
        let k = (rect.width() / tw as f32).min(rect.height() / th as f32);
        let ppp = ctx.pixels_per_point();
        let sz = vec2(tw as f32 * k, th as f32 * k);
        let c = rect.center();
        let min = pos2(((c.x - sz.x / 2.0) * ppp).round() / ppp, ((c.y - sz.y / 2.0) * ppp).round() / ppp);
        painter.image(tex.id(), Rect::from_min_size(min, sz), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }

    /// Instanz-Symbol: CrafterClient-Logo bei Instanzen mit CrafterClient, sonst das Fabric-Logo
    fn draw_inst_icon(&self, painter: &egui::Painter, rect: Rect, crafter_client: bool) {
        if crafter_client { self.draw_logo(painter, rect, Color32::WHITE); } else { self.draw_fabric(painter, rect); }
    }

    /// „Update All“: prüft alle Mods einer Instanz bei Modrinth und wechselt auf die neuesten Versionen.
    fn start_mod_update(&mut self, ctx: &egui::Context, id: &str) -> anyhow::Result<()> {
        if self.mod_update.is_some() { return Ok(()); }
        if self.running.contains(id) || self.starting.get(id).map_or(false, |s| s.error.is_none()) {
            anyhow::bail!("Beende die Instanz zuerst, dann können die Mods aktualisiert werden.");
        }
        let inst = self.store.get(id).cloned().ok_or_else(|| anyhow::anyhow!("Instanz nicht gefunden."))?;
        let dir = self.store.dir(id)?;
        let mc = if inst.mc_version.is_empty() { config::MC_VERSION.to_string() } else { inst.mc_version.clone() };
        let loader = if inst.loader.is_empty() { "fabric".to_string() } else { inst.loader.clone() };
        self.mod_update = Some((id.to_string(), "Mods werden geprüft …".into()));
        let (t, ctx, id) = (self.tx.clone(), ctx.clone(), id.to_string());
        std::thread::spawn(move || {
            let res = modhub::update_mods(&dir, &mc, &loader, &|text| { let _ = t.send(Msg::ModUpdateProgress(id.clone(), text)); ctx.request_repaint(); });
            let _ = t.send(Msg::ModUpdateDone(id, res.map_err(|e| e.to_string())));
            ctx.request_repaint();
        });
        Ok(())
    }

    /// Sucht im Hintergrund nach einem Update und lädt es herunter.
    fn start_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.update_busy || self.pending_update.is_some() { return; }
        self.update_busy = true;
        self.update_manual = manual;
        let (t, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            updater::run(&|e| { let _ = t.send(Msg::Update(e)); ctx.request_repaint(); });
        });
    }

    /// Installiert ein bereitliegendes Update, sobald nichts gespielt oder gestartet wird.
    fn try_install_update(&mut self, ctx: &egui::Context) {
        let Some((path, version)) = self.pending_update.clone() else { return };
        let idle = self.running.is_empty() && self.starting.values().all(|s| s.error.is_some()) && self.login.is_none();
        if !idle {
            if !self.update_notified {
                self.update_notified = true;
                self.say(format!("Update v{version} ist bereit. Du kannst es installieren, sobald du nicht mehr spielst."), false);
            }
            return;
        }
        // Nie ungefragt eine EXE starten: erst der Nutzer bestätigt die Installation.
        match self.update_choice {
            Some(true) => {}
            Some(false) => return, // „Später“: bleibt liegen (Einstellungen > Updates) bzw. bis zum nächsten Start
            None => {
                let mut choice = None;
                egui::Window::new("Update verfügbar")
                    .collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.label(format!("Version v{version} des Launchers ist bereit zur Installation."));
                        ui.label("Der Launcher wird dabei kurz geschlossen und startet danach neu.");
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("Jetzt installieren").clicked() { choice = Some(true); }
                            if ui.button("Später").clicked() { choice = Some(false); }
                        });
                    });
                self.update_choice = choice;
                if choice != Some(true) { return; }
            }
        }
        self.pending_update = None;
        self.update_choice = None;
        match updater::install(&path) {
            Ok(()) => {
                self.say(format!("Update v{version} wird installiert – der Launcher startet gleich neu."), false);
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(e) => {
                self.say(format!("Update v{version}: {e}"), true);
                crate::util::open_url(updater::RELEASES_PAGE);
            }
        }
    }

    fn say(&mut self, text: impl Into<String>, error: bool) { self.toast = Some((text.into(), error, Instant::now())); }

    fn handle_msgs(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Progress { id, percent, text } => { let s = self.starting.entry(id).or_default(); s.percent = percent; s.text = text; }
                Msg::Started { id } => {
                    self.starting.remove(&id);
                    self.store.touch(&id);
                    // Discord: Version zeigen, Zeitnehmer der Instanz
                    let mc = self.store.get(&id).map(|i| i.mc_version.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| config::MC_VERSION.to_string());
                    self.presence.instance_started(&id, &mc);
                    self.running.insert(id);
                }
                Msg::Failed { id, error } => { self.starting.insert(id, LaunchState { percent: 0, text: String::new(), error: Some(error) }); }
                Msg::Exited { id, played_ms } => { self.presence.instance_ended(&id); /* Discord: Launcher-Zeitnehmer läuft weiter */ self.running.remove(&id); self.store.add_playtime(&id, played_ms); self.recent_at = None; }
                Msg::Recent(items) => self.on_recent(ctx, items),
                Msg::Ping(ip, r) => { self.pinging.remove(&ip); self.pings.insert(ip, (r, Instant::now())); }
                Msg::News(n) => self.news = n,
                Msg::ModUpdateProgress(inst, text) => { if let Some(u) = self.mod_update.as_mut() { if u.0 == inst { u.1 = text; } } }
                Msg::ModUpdateDone(inst, res) => {
                    self.mod_update = None;
                    match res {
                        Ok(r) => {
                            let mods = |n: usize| if n == 1 { "1 Mod".to_string() } else { format!("{n} Mods") };
                            let text = match (r.updated, r.failed) {
                                (0, 0) => "Alle Mods sind aktuell.".to_string(),
                                (u, 0) => format!("{} aktualisiert.", mods(u)),
                                (0, f) => format!("{} konnten nicht aktualisiert werden.", mods(f)),
                                (u, f) => format!("{} aktualisiert, {} fehlgeschlagen.", mods(u), f),
                            };
                            let text = if r.deps > 0 { format!("{text} ({} neu benötigt)", if r.deps == 1 { "1 Abhängigkeit".to_string() } else { format!("{} Abhängigkeiten", r.deps) }) } else { text };
                            self.mod_update_done = Some((text, r.updated == 0 && r.failed > 0, Instant::now()));
                        }
                        Err(e) => self.mod_update_done = Some((format!("Update fehlgeschlagen: {e}"), true, Instant::now())),
                    }
                    // Liste neu einlesen, damit die neuen Versionen sofort zu sehen sind
                    if self.detail.as_ref().map_or(false, |d| d.id == inst) { self.detail_reload_content(ctx, &inst); }
                }
                Msg::Update(ev) => match ev {
                    updater::Event::UpToDate => {
                        self.update_busy = false;
                        if self.update_manual { self.say(format!("Der Launcher ist aktuell (v{}).", config::LAUNCHER_VERSION), false); }
                    }
                    updater::Event::Found(v) => self.say(format!("Update v{v} wird heruntergeladen …"), false),
                    updater::Event::Ready { version, path } => { self.update_busy = false; self.pending_update = Some((path, version)); self.update_notified = false; }
                    updater::Event::Failed(e) => {
                        self.update_busy = false;
                        eprintln!("[update] {e}");
                        if self.update_manual { self.say(format!("Update fehlgeschlagen: {e}"), true); }
                    }
                },
                Msg::NewsImage(i, b) => { if let Some(t) = decode(ctx, &format!("news{i}"), &b) { self.news_tex.insert(i, t); } }
                Msg::LoginDone(id, res) => {
                    if id != self.login_id { continue; } // abgelöste Anmeldung
                    match res {
                        Ok(name) => {
                            self.login = None;
                            self.settings.player_name = name.clone();
                            let _ = self.settings.save();
                            self.reload_accounts(ctx);
                            self.say(format!("Angemeldet als {name}."), false);
                        }
                        Err(e) if e.is_empty() => self.login = None,
                        Err(e) => { self.login = None; self.say(e, true); }
                    }
                }
                Msg::AccountsChanged => self.reload_accounts(ctx),
                Msg::SetPlayerName(n) => { self.settings.player_name = n; let _ = self.settings.save(); }
                Msg::Warn(w) => self.say(w, true),
                Msg::SkinFound(k, r) => self.on_skin_found(ctx, k, r),
                Msg::SkinSuggested(v) => self.skins.suggested = v,
                Msg::SkinsChanged => self.refresh_skins(ctx),
                Msg::CapesChanged => self.rebuild_view_tex(ctx),
                Msg::CosmeticsChanged => self.refresh_cosmetics(ctx),
                Msg::MosaicPage { req, append, res } => self.on_mosaic_page(req, append, res),
                Msg::MosaicTags(r) => { if let Ok(t) = r { self.skins.m.tag_list = t; } }
                Msg::MosaicPic(url, r) => self.on_mosaic_pic(ctx, url, r),
                Msg::Img(k, data) => self.img_ready(ctx, k, data),
                Msg::DetailLocal { inst, infos } => self.on_detail_local(inst, infos),
                Msg::DetailMeta { inst, metas } => self.on_detail_meta(inst, metas),
                Msg::MrSearch { req, res } => self.on_mr_search(ctx, req, res),
                Msg::MrOwners(o) => self.on_mr_owners(o),
                Msg::McVersions(v) => { self.mc_loading = false; if !v.is_empty() { self.mc_versions = v; } }
                Msg::MrProject { pid, res } => self.on_mr_project(ctx, pid, res),
                Msg::MrVersions { pid, res } => self.on_mr_versions(pid, res),
                Msg::MrInstalled { pid, ty, world_name, res } => self.on_mr_installed(pid, ty, world_name, res),
                Msg::MosaicPng { skin, select, res } => self.on_mosaic_png(ctx, skin, select, res),
            }
        }
    }

    // ---------- Konten ----------
    fn reload_accounts(&mut self, ctx: &egui::Context) {
        self.acc = self.accounts.read();
        self.account_tex.clear();
        for a in &self.acc.accounts {
            if let Some(t) = self.accounts.read_skin(&a.uuid).and_then(|p| face_texture(ctx, &format!("face-{}", a.uuid), &p)) {
                self.account_tex.insert(a.uuid.clone(), t);
            }
        }
        self.rebuild_view_tex(ctx);
    }

    /// Anmeldung im Hintergrund (Browser oder Gerätecode).
    fn begin_login(&mut self, ctx: &egui::Context, method: Method) {
        if let Some(l) = &self.login { l.cancel.store(true, Ordering::Relaxed); }
        self.login_id += 1;
        let (id, cancel) = (self.login_id, Arc::new(AtomicBool::new(false)));
        self.login = Some(LoginUi {
            cancel: cancel.clone(),
        });
        let (tx, ctx, accounts, vault, skin_store, cape_store) = (self.tx.clone(), ctx.clone(), self.accounts.clone(), self.vault.clone(), self.skin_store.clone(), self.cape_store.clone());
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<String> {
                let on_url = |_: &str| {};
                let on_code = |_: &str, _: &str| {};
                let r = msauth::login(method, &cancel, &on_url, &on_code)?;
                let p = r.profile;
                accounts.upsert(&p.uuid, &p.name, p.skin.as_ref().map(|s| s.variant.as_str()))?;
                if let Some(rt) = &r.refresh_token { vault.set(&p.uuid, rt); } // für die Online-Anmeldung beim Spielstart
                let _ = cape_store.save_from_profile(&p); // Mojang-Capes für Vorschau und Skin-Bearbeiten
                // Der Skin des Kontos kommt in die Skin-Bibliothek und wird gewählt
                if let Ok(Some(png)) = accounts.sync_skin(&p) {
                    let model = p.skin.as_ref().map(|s| s.variant.clone()).unwrap_or_else(|| "classic".into());
                    let _ = skin_store.add(&p.name, &model, "microsoft", &png, true);
                }
                Ok(p.name)
            })();
            let _ = tx.send(Msg::SkinsChanged);
            let res = res.map_err(|e| if e.downcast_ref::<msauth::Cancelled>().is_some() { String::new() } else { format!("{e:#}") });
            let _ = tx.send(Msg::LoginDone(id, res));
            ctx.request_repaint();
        });
    }

    fn cancel_login(&mut self) {
        if let Some(l) = self.login.take() { l.cancel.store(true, Ordering::Relaxed); }
    }

    /// Name und Skin eines Kontos beim Wechsel aktualisieren (ohne Internet bleibt der gespeicherte Skin).
    fn refresh_account_bg(&self, ctx: &egui::Context, acc: Account) {
        let (tx, ctx, accounts, skin_store) = (self.tx.clone(), ctx.clone(), self.accounts.clone(), self.skin_store.clone());
        std::thread::spawn(move || {
            if let Ok(p) = msauth::fetch_public_skin(&acc.uuid) {
                if !p.name.is_empty() && p.name != acc.name {
                    accounts.update(&acc.uuid, Some(&p.name), None);
                    let _ = tx.send(Msg::SetPlayerName(p.name.clone()));
                }
                let model = p.skin.as_ref().map(|s| s.variant.clone()).unwrap_or_else(|| "classic".into());
                if let Ok(Some(png)) = accounts.sync_skin(&Profile { uuid: acc.uuid.clone(), ..p.clone() }) {
                    let _ = skin_store.add(&p.name, &model, "microsoft", &png, true);
                }
            }
            let _ = tx.send(Msg::SkinsChanged);
            let _ = tx.send(Msg::AccountsChanged);
            ctx.request_repaint();
        });
    }

    fn account_action(&mut self, ctx: &egui::Context, act: AccAct) {
        match act {
            // direkt im Launcher-Browser anmelden (kein Auswahl-Dialog mehr)
            AccAct::Add => self.begin_login(ctx, Method::Browser),
            AccAct::Switch(uuid) => match self.accounts.set_active(&uuid) {
                Ok(a) => {
                    self.settings.player_name = a.name.clone();
                    let _ = self.settings.save();
                    self.reload_accounts(ctx);
                    self.refresh_account_bg(ctx, a);
                }
                Err(e) => self.say(e.to_string(), true),
            },
            AccAct::Resync => {
                if let Some(a) = self.acc.active_account().cloned() { self.refresh_account_bg(ctx, a); self.say("Skin wird neu geladen …", false); }
            }
            AccAct::Logout => {
                let Some(a) = self.acc.active_account().cloned() else { return };
                self.vault.delete(&a.uuid);
                if let Some(next) = self.accounts.remove(&a.uuid) {
                    self.settings.player_name = next.name.clone();
                    let _ = self.settings.save();
                    self.refresh_account_bg(ctx, next);
                }
                self.reload_accounts(ctx);
                self.say("Abgemeldet.", false);
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, id: &str) {
        let quick_world = self.quick_world.take();
        let quick_server = self.quick_server.take().filter(|s| crate::content::valid_address(s));
        if self.running.contains(id) || self.starting.get(id).map(|s| s.error.is_none()).unwrap_or(false) { return; }
        let Some(inst) = self.store.get(id).cloned() else { return };
        let Ok(inst_dir) = self.store.dir(id) else { return };
        if let Err(e) = self.settings.save() { self.say(format!("Einstellungen nicht gespeichert: {e}"), true); }
        let _ = self.store.select(id);
        if let Some(s) = &quick_server { crate::content::mark_server(&inst_dir, s); } // für „Quick Start“
        let waiting = !self.starting.is_empty();
        self.starting.insert(id.to_string(), LaunchState {
            percent: 0, error: None,
            text: if waiting { "Wartet, bis die vorherige Instanz fertig gestartet ist …".into() } else { String::new() },
        });
        let (tx, ctx, settings, id) = (self.tx.clone(), ctx.clone(), self.settings.clone(), id.to_string());
        let (accounts, vault) = (self.accounts.clone(), self.vault.clone());
        let (skin_store, skin_server) = (self.skin_store.clone(), self.skin_server.clone());
        std::thread::spawn(move || {
            let q = LAUNCH_QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            let progress = |percent: u32, text: String| {
                let _ = tx.send(Msg::Progress { id: id.clone(), percent, text });
                ctx.request_repaint();
            };
            let _ = &progress;
            // Online (Microsoft-Konto): Minecraft spricht direkt mit Mojang, dadurch klappen Online-Server.
            let auth = if settings.online_mode {
                let (auth, warn) = online_auth(&accounts, &vault, &progress, &tx);
                if let Some(w) = warn { let _ = tx.send(Msg::Warn(w)); }
                auth
            } else { None };
            // Gewählten Skin auch im Spiel anzeigen (nur offline; gilt für jede Instanz, mit oder ohne Client)
            let mut skin_agent = None;
            if auth.is_none() && skin_store.get_selected().is_some() {
                progress(1, "Skin-Dienst vorbereiten …".into());
                let r = (|| -> anyhow::Result<(std::path::PathBuf, String)> {
                    let gd = paths::game_dir();
                    let jar = crate::authlib::ensure_injector(&gd.join(".internal"))?;
                    let mut g = skin_server.lock().unwrap_or_else(|e| e.into_inner());
                    if g.is_none() { *g = Some(SkinServer::start(skin_store.clone(), config::LAUNCHER_VERSION, &gd.join(".internal").join("skinserver-key.pem"))?); }
                    let s = g.as_ref().unwrap();
                    s.set_player(&settings.player_name, &crate::profile::offline_uuid(&settings.player_name));
                    Ok((jar, s.api_root()))
                })();
                match r {
                    Ok(a) => skin_agent = Some(a),
                    Err(_) => progress(1, "Skin-Dienst nicht verfügbar – Minecraft startet ohne eigenen Skin.".into()),
                }
            }
            let res = launch_game(
                LaunchReq { settings: &settings, instance: &inst, game_dir: &paths::game_dir(), instance_dir: &inst_dir,
                    quick_world, quick_server, auth, skin_agent },
                &progress,
            );
            match res {
                Ok(mut child) => {
                    let _ = tx.send(Msg::Started { id: id.clone() });
                    ctx.request_repaint();
                    drop(q);
                    let t0 = Instant::now();
                    let _ = child.wait();
                    let _ = tx.send(Msg::Exited { id, played_ms: t0.elapsed().as_millis() as u64 });
                }
                Err(e) => { let _ = tx.send(Msg::Failed { id, error: format!("{e:#}") }); }
            }
            ctx.request_repaint();
        });
    }

    fn busy(&self, id: &str) -> bool { self.starting.get(id).map(|s| s.error.is_none()).unwrap_or(false) }

    // ---------- Rahmen: Seitenleiste, Titelleiste, News ----------
    fn sidebar(&mut self, ctx: &egui::Context) {
        let pal = self.pal.clone();
        egui::SidePanel::left("nav").exact_width(140.0).resizable(false)
            .frame(egui::Frame::none().fill(pal.solid_glass())).show_separator_line(false).show(ctx, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0_f32, pal.line()));
            self.draw_logo(ui.painter(), Rect::from_center_size(pos2(r.center().x, r.top() + 52.0), vec2(56.0, 56.0)), Color32::WHITE);
            let nav = |ui: &mut egui::Ui, this: &mut Self, tab: Tab, ic: Icon, label: &str, y: f32| {
                let rect = Rect::from_min_size(pos2(r.left() + 12.0, r.top() + y), vec2(116.0, 82.0));
                let resp = ui.interact(rect, ui.id().with(label), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let on = this.tab == tab;
                if on { ui.painter().rect_filled(rect, Rounding::same(12.0), pal.sel); }
                else if resp.hovered() { ui.painter().rect_filled(rect, Rounding::same(12.0), pal.ov(0.06)); }
                if on || resp.hovered() {
                    // dunkler Außenring + feine helle Innenlinie
                    ui.painter().rect_stroke(rect.expand(1.5), Rounding::same(13.5), Stroke::new(1.5_f32, Color32::from_black_alpha(if on { 120 } else { 60 })));
                    ui.painter().rect_stroke(rect.shrink(0.75), Rounding::same(11.25), Stroke::new(1.5_f32, Color32::from_white_alpha(if on { 85 } else { 38 })));
                }
                let col = if on { pal.text } else { pal.muted };
                ui.painter().circle_filled(pos2(0.0, 0.0), 0.0, col);
                ui::icon(ui.painter(), ic, Rect::from_center_size(rect.center_top() + vec2(0.0, 27.0), vec2(30.0, 30.0)), col);
                ui.painter().text(rect.center_top() + vec2(0.0, 61.0), Align2::CENTER_CENTER, label, display(14.0), col);
                if resp.clicked() { this.tab = tab; if tab == Tab::Instances { this.detail = None; this.browse = None; } }
            };
            nav(ui, self, Tab::Play, Icon::Play, "SPIELEN", 112.0);
            nav(ui, self, Tab::Instances, Icon::Layers, "INSTANZEN", 202.0);
            nav(ui, self, Tab::Skins, Icon::Person, "SKINS", 292.0);
            nav(ui, self, Tab::Cosmetics, Icon::Star, "COSMETICS", 382.0);
            nav(ui, self, Tab::Settings, Icon::Sliders, "OPTIONEN", r.height() - 146.0);
            ui.painter().text(pos2(r.center().x, r.bottom() - 34.0), Align2::CENTER_CENTER,
                format!("v{}", config::LAUNCHER_VERSION), body(19.0), pal.muted);
        });
    }

    fn topbar(&mut self, ctx: &egui::Context) {
        let pal = self.pal.clone();
        egui::TopBottomPanel::top("top").exact_height(76.0).frame(egui::Frame::none()).show(ctx, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0_f32, pal.line()));
            let drag = ui.interact(r, ui.id().with("drag"), Sense::click_and_drag());
            if drag.drag_started() { ctx.send_viewport_cmd(ViewportCommand::StartDrag); }
            let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if drag.double_clicked() { ctx.send_viewport_cmd(ViewportCommand::Maximized(!maxed)); }

            ui.painter().text(pos2(r.left() + 32.0, r.top() + 29.0), Align2::LEFT_CENTER, "CRAFTERCLIENT", display_bold(24.0), pal.text);
            ui.painter().text(pos2(r.left() + 32.0, r.top() + 55.0), Align2::LEFT_CENTER, format!("v{}", config::LAUNCHER_VERSION), body(19.0), pal.muted);

            let inner = Rect::from_min_max(pos2(r.left(), r.top() + 18.0), pos2(r.right() - 20.0, r.bottom() - 18.0));
            ui.allocate_ui_at_rect(inner, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let red = pal.red;
                    if ui::icon_button(ui, &pal, Icon::Close, 40.0, red).clicked() { ctx.send_viewport_cmd(ViewportCommand::Close); }
                    if ui::icon_button(ui, &pal, if maxed { Icon::Restore } else { Icon::Maximize }, 40.0, pal.ov(0.14)).clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maxed));
                    }
                    if ui::icon_button(ui, &pal, Icon::Minimize, 40.0, pal.ov(0.14)).clicked() { ctx.send_viewport_cmd(ViewportCommand::Minimized(true)); }
                    // Konto: Anmelden-Knopf oder Konto-Menü
                    let acc = self.acc.clone();
                    let tex = self.account_tex.clone();
                    let active = acc.active_account().cloned();
                    let label = active.as_ref().map(|a| a.name.to_uppercase()).unwrap_or_else(|| "MIT MICROSOFT ANMELDEN".into());
                    let g = ui.painter().layout_no_wrap(label, display_bold(13.0), pal.text);
                    let width = g.size().x + if active.is_some() { 24.0 + 12.0 + 12.0 + 30.0 } else { 64.0 };
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    ui.painter().rect(rect, Rounding::same(8.0), if resp.hovered() { pal.ov(0.14) } else { pal.ov(0.06) }, Stroke::new(1.0_f32, pal.line()));
                    let mut tx = rect.left() + 44.0;
                    match active.as_ref().and_then(|a| tex.get(&a.uuid)) {
                        Some(t) => {
                            tx = rect.left() + 46.0;
                            ui.painter().image(t.id(), Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(24.0, 24.0)),
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        None => ui::icon(ui.painter(), Icon::Person, Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), vec2(22.0, 22.0)), pal.muted),
                    }
                    let gh = g.size().y;
                    ui.painter().galley(pos2(tx, rect.center().y - gh / 2.0), g, pal.text);
                    if active.is_some() {
                        ui::icon(ui.painter(), Icon::Down, Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), vec2(16.0, 16.0)), pal.muted);
                    }
                    let pid = ui.make_persistent_id("acc-menu");
                    let mut act: Option<AccAct> = None;
                    if resp.clicked() {
                        if active.is_none() { act = Some(AccAct::Add); } else { ui.memory_mut(|m| m.toggle_popup(pid)); }
                    }
                    egui::popup_below_widget(ui, pid, &resp, |ui| {
                        ui.set_min_width(260.0);
                        for a in &acc.accounts {
                            let on = acc.active.as_deref() == Some(&a.uuid);
                            let (r, rr) = ui.allocate_exact_size(vec2(260.0, 36.0), Sense::click());
                            let rr = rr.on_hover_cursor(CursorIcon::PointingHand);
                            if rr.hovered() { ui.painter().rect_filled(r, Rounding::same(6.0), pal.ov(0.08)); }
                            match tex.get(&a.uuid) {
                                Some(t) => { ui.painter().image(t.id(), Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(22.0, 22.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                                None => ui::icon(ui.painter(), Icon::Person, Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(20.0, 20.0)), pal.muted),
                            }
                            ui.painter().text(r.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, &a.name, body(20.0), pal.text);
                            if on { ui.painter().text(r.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, "AKTIV", display(9.0), pal.accent_text); }
                            if rr.clicked() { if !on { act = Some(AccAct::Switch(a.uuid.clone())); } ui.memory_mut(|m| m.close_popup()); }
                        }
                        ui.separator();
                        let row = |ui: &mut egui::Ui, text: &str, col: Color32| -> bool {
                            let (r, rr) = ui.allocate_exact_size(vec2(260.0, 34.0), Sense::click());
                            let rr = rr.on_hover_cursor(CursorIcon::PointingHand);
                            if rr.hovered() { ui.painter().rect_filled(r, Rounding::same(6.0), pal.ov(0.08)); }
                            ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, text, body(20.0), col);
                            rr.clicked()
                        };
                        if row(ui, "+  Konto hinzufügen", pal.text) { act = Some(AccAct::Add); ui.memory_mut(|m| m.close_popup()); }
                        if row(ui, "Skin neu laden", pal.text) { act = Some(AccAct::Resync); ui.memory_mut(|m| m.close_popup()); }
                        if row(ui, "Abmelden", pal.err_text) { act = Some(AccAct::Logout); ui.memory_mut(|m| m.close_popup()); }
                    });
                    if let Some(act) = act { self.account_action(ctx, act); }
                });
            });
        });
    }

    fn news_panel(&mut self, ctx: &egui::Context) {
        let pal = self.pal.clone();
        egui::SidePanel::right("news").exact_width(350.0).resizable(false)
            .frame(egui::Frame::none().fill(pal.news_bg()))
            .show_separator_line(false).show(ctx, |ui| {
            let r = ui.max_rect();
            ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0_f32, pal.line()));
            // gleicher Rand links und rechts (16 px); Bild und Text sind genau `nw` breit.
            // Der Bereich reicht 12 px weiter nach rechts, dort sitzt der (schwebende) Scrollbalken, ohne den Rand zu verkleinern.
            const SIDE: f32 = 16.0;
            let nw = r.width() - 2.0 * SIDE;
            let inner = Rect::from_min_max(pos2(r.left() + SIDE, r.top() + 28.0), pos2(r.right() - SIDE + 12.0, r.bottom() - 12.0));
            ui.allocate_ui_at_rect(inner, |ui| {
            ui.label(RichText::new("News").font(body(27.0)).color(pal.text2));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(nw);
                let list = self.news.clone().unwrap_or_default();
                if list.is_empty() {
                    ui.add(egui::Label::new(RichText::new(if self.news.is_none() { "Keine News (offline oder nicht erreichbar)." } else { "Keine News." }).color(pal.muted)).wrap(true));
                }
                for (i, n) in list.iter().enumerate() {
                    let w = ui.available_width();
                    let (rect, _) = ui.allocate_exact_size(vec2(w, (w * 0.56).round()), Sense::hover());
                    if let Some(t) = self.news_tex.get(&i) {
                        egui::Image::new((t.id(), rect.size())).rounding(Rounding::same(10.0)).paint_at(ui, rect);
                        ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, pal.ov(0.28)));
                    } else {
                        ui.painter().rect(rect, Rounding::same(10.0), pal.surface, Stroke::new(1.0_f32, pal.ov(0.28)));
                        self.draw_logo(ui.painter(), Rect::from_center_size(rect.center() - vec2(0.0, 8.0), vec2(56.0, 56.0)), Color32::from_white_alpha(120));
                        ui.painter().text(rect.center_bottom() - vec2(0.0, 12.0), Align2::CENTER_CENTER, "PLATZHALTER", display(10.0), pal.muted);
                    }
                    ui.add_space(6.0);
                    if !n.title.is_empty() { ui.add(egui::Label::new(RichText::new(&n.title).font(body(21.0)).color(pal.text)).wrap(true)); }
                    if !n.text.is_empty() { ui.add(egui::Label::new(RichText::new(&n.text).font(body(18.0)).color(pal.muted)).wrap(true)); }
                    if !n.date.is_empty() { ui.label(RichText::new(&n.date).font(body(17.0)).color(pal.muted)); }
                    ui.add_space(16.0);
                }
            });
            });
        });
    }

    // ---------- Seiten ----------
    fn page_play(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        let sel = self.store.data.selected.clone();
        let Some(inst) = sel.as_deref().and_then(|s| self.store.get(s)).cloned() else {
            ui.add_space(40.0);
            ui.label(RichText::new("Keine Instanz vorhanden. Lege unter INSTANZEN eine an.").color(pal.muted));
            return;
        };
        let avail = ui.available_size();
        // Skin-Render: dein Skin als 3D-Figur statt des Logos
        let hero = self.prefs.skin_render && self.skins.view_tex.is_some();
        let logo = ((avail.y - 250.0).clamp(160.0, 300.0) / 8.0).floor() * 8.0;
        let canvas_h = (avail.y - 190.0).clamp(260.0, 560.0);
        let overlap = canvas_h * 0.22; // der Spielen-Knopf überdeckt ein Stück der Füße
        let total = if hero { canvas_h - overlap + 14.0 + 78.0 + 30.0 + 36.0 } else { logo + 36.0 + 78.0 + 30.0 + 36.0 };
        if self.prefs.skin_render {
            let r = ui.max_rect();
            let tr = Rect::from_min_size(pos2(r.right() - 230.0, r.top() + 22.0), vec2(230.0, 30.0));
            let mut changed = false;
            // eigenes Untergerüst, damit der Schalter keinen Platz im Seitenfluss verbraucht
            let mut child = ui.child_ui(tr, Layout::right_to_left(Align::Center));
            if ui::toggle(&mut child, &pal, &mut self.prefs.skin_anim).changed() { changed = true; }
            child.label(RichText::new("Skin-Animation").font(body(20.0)).color(pal.text));
            if changed { self.save_prefs(ctx); }
        }
        let tag = self.tag_name();
        ui.add_space(((avail.y - total) / 2.0 - 10.0).max(if hero { 34.0 } else { 10.0 }));
        ui.vertical_centered(|ui| {
            if hero {
                let w = canvas_h * 0.9;
                let (alloc, _) = ui.allocate_exact_size(vec2(w, canvas_h - overlap), Sense::hover());
                let canvas = Rect::from_min_size(alloc.min, vec2(w, canvas_h));
                let anim = self.prefs.skin_anim;
                if let (Some(t), Some((f, ms))) = (self.skins.view_tex.as_ref(), self.selected_cape_anim()) { t.set_cape_frame(cosmetics_ui::frame_at(ctx.input(|i| i.time), f, ms)); }
                let head = self.skins.view_tex.as_ref()
                    .and_then(|t| self.skins.home_viewer.show(ui, egui::Id::new("home-viewer"), canvas, t, anim, crate::skinmesh::CAM_DIST));
                // Namensschild über dem Kopf (ohne Konto: „ANMELDEN“)
                if let Some(h) = head {
                    let text = tag.clone().unwrap_or_else(|| "ANMELDEN".into()).to_uppercase();
                    let g = ui.painter().layout_no_wrap(text, display_bold(17.0), Color32::WHITE);
                    let tr = Rect::from_center_size(pos2(h.x, h.y - 22.0), g.size() + vec2(30.0, 18.0));
                    let resp = ui.interact(tr, egui::Id::new("home-tag"), if tag.is_none() { Sense::click() } else { Sense::hover() });
                    ui.painter().rect_filled(tr, Rounding::same(4.0), Color32::from_black_alpha(205));
                    ui.painter().galley(tr.center() - g.size() / 2.0, g, Color32::WHITE);
                    if tag.is_none() { if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() { self.account_action(ctx, AccAct::Add); } }
                }
                ui.add_space(14.0);
            } else {
                let (rect, _) = ui.allocate_exact_size(vec2(logo, logo), Sense::hover());
                self.draw_logo(ui.painter(), rect, Color32::WHITE);
                ui.add_space(36.0);
            }

            // Großer Startknopf mit Fortschritt
            let running = self.running.contains(&inst.id);
            let busy = self.busy(&inst.id);
            let st = self.starting.get(&inst.id).cloned();
            let (rect, resp) = ui.allocate_exact_size(vec2(420.0, 78.0), if running || busy { Sense::hover() } else { Sense::click() });
            let fill = if running || busy { pal.green_dark } else if resp.hovered() { pal.green_hover } else { pal.green };
            if !running && !busy { resp.clone().on_hover_cursor(CursorIcon::PointingHand); }
            ui.painter().rect_filled(rect, Rounding::same(8.0), fill);
            if busy {
                let pc = st.as_ref().map(|s| s.percent).unwrap_or(0) as f32 / 100.0;
                let mut fr = rect; fr.set_width(rect.width() * pc);
                ui.painter().rect_filled(fr, Rounding::same(8.0), pal.green);
            }
            let title = if running { "LÄUFT" } else if busy { "LÄDT …" } else { "SPIELEN" };
            let sub = if busy { st.as_ref().map(|s| s.text.clone()).unwrap_or_default() }
                else { format!("MINECRAFT {} · FABRIC", inst.mc_version.to_uppercase()) };
            ui.painter().text(rect.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, title, display_bold(30.0), Color32::WHITE);
            ui.painter().text(rect.center() + vec2(0.0, 20.0), Align2::CENTER_CENTER, sub, body(16.0), Color32::from_white_alpha(225));
            if resp.clicked() { self.start(ctx, &inst.id); }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let g1 = ui.painter().layout_no_wrap("INSTANZ".into(), display(12.0), pal.muted).size().x;
                let g2 = ui.painter().layout_no_wrap(inst.name.clone(), body(19.0), pal.text).size().x;
                let g3 = ui.painter().layout_no_wrap("WECHSELN".into(), display(12.0), pal.accent_text).size().x;
                ui.add_space(((ui.available_width() - (g1 + g2 + g3 + 24.0)) / 2.0).max(0.0));
                ui.label(RichText::new("INSTANZ").font(display(12.0)).color(pal.muted));
                ui.label(RichText::new(&inst.name).font(body(19.0)).color(pal.text));
                if ui.add(egui::Label::new(RichText::new("WECHSELN").font(display(12.0)).color(pal.accent_text)).sense(Sense::click()))
                    .on_hover_cursor(CursorIcon::PointingHand).clicked() { self.tab = Tab::Instances; }
            });
            ui.add_space(6.0);
            match st.as_ref().and_then(|s| s.error.clone()) {
                Some(err) => {
                    ui.label(RichText::new(err).font(body(18.0)).color(pal.err_text));
                    if ui::pill_button(ui, &pal, "OK", vec2(70.0, 28.0), 12.0).clicked() { self.starting.remove(&inst.id); }
                }
                None => { ui.label(RichText::new(if running { "Minecraft läuft. Viel Spaß!" } else if busy { "" } else { "Bereit." }).font(body(18.0)).color(pal.muted)); }
            }
        });
    }

    fn page_instances(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        enum Act { Open(String), Select(String), Play(String), Folder(String), SetGroup(String, Option<String>), Dialog(Dialog), ToggleGroup(String), PlayRecent(String, bool, String) }
        let mut acts: Vec<Act> = vec![];
        // Quick Start: Liste alle 15 Sekunden im Hintergrund auffrischen
        if !self.recent_loading && self.recent_at.map_or(true, |t| t.elapsed() > Duration::from_secs(15)) { self.refresh_recent(ctx); }
        ctx.request_repaint_after(Duration::from_secs(15));

        ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            ui.add_space(26.0);
            if let Some((id, server, target)) = self.quick_start(ui, ctx) { acts.push(Act::PlayRecent(id, server, target)); }
            ui.label(RichText::new("Instances").font(body(30.0)).color(pal.text));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 2.0 * 10.0 - 200.0 - 176.0;
                ui.add_sized([w.max(120.0), 40.0], egui::TextEdit::singleline(&mut self.search).hint_text(RichText::new("Instanzen durchsuchen …").color(pal.muted)).margin(vec2(36.0, 8.0)));
                let sr = ui.min_rect();
                ui::icon(ui.painter(), Icon::Search, Rect::from_center_size(pos2(sr.left() + 18.0, sr.center().y), vec2(18.0, 18.0)), pal.muted);
                if ui::pill_button(ui, &pal, "+  NEUE GRUPPE", vec2(190.0, 40.0), 12.0).clicked() { acts.push(Act::Dialog(Dialog::NewGroup(String::new()))); }
                if ui::green_button(ui, &pal, "+  NEUE INSTANZ", vec2(166.0, 40.0), 12.0, true).clicked() { acts.push(Act::Dialog(Dialog::NewInstance)); }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let sorts = [(Sort::Name, "Name"), (Sort::Last, "Zuletzt gespielt"), (Sort::Time, "Spielzeit"), (Sort::Created, "Erstellt"), (Sort::Version, "Minecraft-Version")];
                let items: Vec<String> = sorts.iter().map(|s| format!("Sortieren: {}", s.1)).collect();
                let cur = sorts.iter().position(|s| s.0 == self.sort).unwrap_or(0);
                if let Some(i) = ui::combo(ui, &pal, "sort", 232.0, 40.0, &items[cur], &items, cur) { self.sort = sorts[i].0; }
                let gf = ["Eigene Gruppen", "Keine Gruppierung", "Minecraft-Version", "CrafterClient"];
                let gitems: Vec<String> = gf.iter().map(|g| format!("Gruppe: {g}")).collect();
                let gcur = (self.group_filter as usize).min(gf.len() - 1);
                if let Some(i) = ui::combo(ui, &pal, "gf", 232.0, 40.0, &gitems[gcur], &gitems, gcur) { self.group_filter = i as u8; }
            });
            ui.add_space(12.0);

            let q = self.search.to_lowercase();
            let groups = self.store.data.groups.clone();
            let all: Vec<Instance> = self.store.data.list.iter().filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q)).cloned().collect();
            struct Section { gid: Option<String>, key: String, name: String, members: Vec<Instance>, header: bool }
            let ver_key = |v: &str| -> Vec<u32> { v.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect() };
            let mut sections: Vec<Section> = vec![];
            match self.group_filter {
                1 => sections.push(Section { gid: None, key: "_flat".into(), name: String::new(), members: all, header: false }),
                2 => {
                    let mut vs: Vec<String> = all.iter().map(|i| i.mc_version.clone()).collect();
                    vs.sort(); vs.dedup();
                    vs.sort_by_key(|v| std::cmp::Reverse(ver_key(v)));
                    for v in vs {
                        let members: Vec<Instance> = all.iter().filter(|i| i.mc_version == v).cloned().collect();
                        sections.push(Section { gid: None, key: format!("_v{v}"), name: if v.is_empty() { "Unbekannt".into() } else { v }, members, header: true });
                    }
                }
                3 => {
                    for (client, name) in [(true, "CrafterClient"), (false, "Ohne CrafterClient")] {
                        let members: Vec<Instance> = all.iter().filter(|i| i.crafter_client == client).cloned().collect();
                        if !members.is_empty() { sections.push(Section { gid: None, key: format!("_cc{client}"), name: name.into(), members, header: true }); }
                    }
                }
                _ => {
                    for g in &groups {
                        let members: Vec<Instance> = all.iter().filter(|i| i.group.as_ref() == Some(&g.id)).cloned().collect();
                        sections.push(Section { gid: Some(g.id.clone()), key: g.id.clone(), name: g.name.clone(), members, header: true });
                    }
                    let none: Vec<Instance> = all.iter().filter(|i| i.group.is_none()).cloned().collect();
                    if !none.is_empty() { sections.push(Section { gid: None, key: "_none".into(), name: "Ohne Gruppe".into(), members: none, header: true }); }
                }
            }
            for sec in &sections {
                let (gid, gname) = (&sec.gid, &sec.name);
                let mut members = sec.members.clone();
                match self.sort {
                    Sort::Name => members.sort_by_key(|i| i.name.to_lowercase()),
                    Sort::Last => members.sort_by_key(|i| std::cmp::Reverse(i.last_played)),
                    Sort::Time => members.sort_by_key(|i| std::cmp::Reverse(i.playtime_ms)),
                    Sort::Created => members.sort_by_key(|i| std::cmp::Reverse(i.created)),
                    Sort::Version => members.sort_by_key(|i| std::cmp::Reverse(ver_key(&i.mc_version))),
                }
                let key = sec.key.clone();
                let open = !sec.header || !self.collapsed.contains(&key);
                if sec.header { ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 40.0, 28.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    ui::icon(ui.painter(), if open { Icon::Up } else { Icon::Down }, Rect::from_center_size(r.left_center() + vec2(9.0, 0.0), vec2(16.0, 16.0)), pal.text2);
                    ui.painter().text(r.left_center() + vec2(26.0, 0.0), Align2::LEFT_CENTER,
                        format!("{} ({})", gname.to_uppercase(), members.len()), display_bold(13.0), pal.text2);
                    if resp.clicked() { acts.push(Act::ToggleGroup(key.clone())); }
                    if let Some(g) = gid {
                        let (r2, r2resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                        ui::icon(ui.painter(), Icon::Dots, r2.shrink(4.0), pal.muted);
                        let pid = ui.make_persistent_id(("gmenu", g));
                        if r2resp.clicked() { ui.memory_mut(|m| m.toggle_popup(pid)); }
                        egui::popup_below_widget(ui, pid, &r2resp, |ui| {
                            ui.set_min_width(150.0);
                            if ui.button("Umbenennen").clicked() { acts.push(Act::Dialog(Dialog::RenameGroup(g.clone(), gname.clone()))); ui.memory_mut(|m| m.close_popup()); }
                            if ui.button("Gruppe löschen").clicked() { acts.push(Act::Dialog(Dialog::RenameGroup(g.clone(), String::new()))); ui.memory_mut(|m| m.close_popup()); }
                        });
                    }
                }); }
                if !open { ui.add_space(6.0); continue; }
                if members.is_empty() && gid.is_some() {
                    ui.label(RichText::new("Diese Gruppe ist leer. Füge Instanzen über das Menü einer Karte hinzu.").font(body(17.0)).color(pal.muted));
                }
                ui.add_space(6.0);

                let gap = 14.0;
                let cols = if ui.available_width() >= 1000.0 { 3 } else if ui.available_width() >= 640.0 { 2 } else { 1 };
                let cw = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
                for row in members.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for i in row {
                            let (rect, resp) = ui.allocate_exact_size(vec2(cw - 0.5, 128.0), Sense::click());
                            let selected = self.store.data.selected.as_deref() == Some(&i.id);
                            let running = self.running.contains(&i.id);
                            // gleicher Untergrund wie die Cape-Kacheln: durchscheinende Fläche, beim Überfahren etwas heller
                            ui.painter().rect(rect, Rounding::same(12.0), if resp.hovered() { pal.ov(0.07) } else { pal.card() },
                                if selected { Stroke::new(1.75_f32, pal.green) } else { Stroke::new(1.0_f32, pal.line()) });
                            if resp.hovered() { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                            if resp.clicked() { acts.push(Act::Open(i.id.clone())); }
                            if i.builtin {
                                ui.painter().text(rect.right_top() + vec2(-12.0, 11.0), Align2::RIGHT_CENTER, "STANDARD", display(8.0), pal.muted);
                            }
                            // Icon
                            let ib = Rect::from_min_size(rect.left_top() + vec2(16.0, 36.0), vec2(56.0, 56.0));
                            ui.painter().rect(ib, Rounding::same(10.0), pal.ov(0.05), Stroke::new(1.0_f32, pal.line()));
                            self.draw_inst_icon(ui.painter(), ib.shrink(if i.crafter_client { 6.0 } else { 10.0 }), i.crafter_client);
                            // Text
                            let tx = rect.left() + 88.0;
                            let tw = (rect.width() - 270.0).max(60.0);
                            let tp = ui.painter().with_clip_rect(Rect::from_min_size(pos2(tx, rect.top()), vec2(tw, rect.height())));
                            tp.text(pos2(tx, rect.top() + 32.0), Align2::LEFT_CENTER, &i.name, body(25.0), pal.text);
                            tp.text(pos2(tx, rect.top() + 58.0), Align2::LEFT_CENTER, format!("Fabric {}", i.mc_version), body(17.0), pal.muted);
                            let info = if running { "Läuft".to_string() } else { fmt_playtime(i.playtime_ms) };
                            let g = ui.painter().layout(info, body(17.0), pal.muted, tw);
                            tp.galley(pos2(tx, rect.top() + 72.0), g, pal.muted);
                            // Spielen + Menü
                            let pb = Rect::from_min_size(pos2(rect.right() - 16.0 - 28.0 - 8.0 - 118.0, rect.center().y - 22.0), vec2(118.0, 44.0));
                            let id = resp.id.with("play");
                            let presp = ui.interact(pb, id, if running || self.busy(&i.id) { Sense::hover() } else { Sense::click() });
                            let en = !(running || self.busy(&i.id));
                            ui.painter().rect_filled(pb, Rounding::same(7.0), if !en { pal.pill } else if presp.hovered() { pal.green_hover } else { pal.green });
                            if en { presp.clone().on_hover_cursor(CursorIcon::PointingHand); }
                            ui::icon(ui.painter(), Icon::Play, Rect::from_center_size(pb.left_center() + vec2(20.0, 0.0), vec2(14.0, 14.0)), Color32::WHITE);
                            ui.painter().text(pb.center() + vec2(14.0, 0.0), Align2::CENTER_CENTER, if running { "LÄUFT" } else { "SPIELEN" }, display_bold(13.0), Color32::WHITE);
                            if presp.clicked() { acts.push(Act::Play(i.id.clone())); }

                            let mb = Rect::from_center_size(pos2(rect.right() - 16.0 - 14.0, rect.center().y), vec2(28.0, 28.0));
                            let mresp = ui.interact(mb, resp.id.with("menu"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            ui::icon(ui.painter(), Icon::Dots, mb.shrink(4.0), pal.text2);
                            let pid = resp.id.with("pop");
                            if mresp.clicked() { ui.memory_mut(|m| m.toggle_popup(pid)); }
                            egui::popup_below_widget(ui, pid, &mresp, |ui| {
                                ui.set_min_width(170.0);
                                let close = |ui: &mut egui::Ui| ui.memory_mut(|m| m.close_popup());
                                if ui.button("Auswählen").clicked() { acts.push(Act::Select(i.id.clone())); close(ui); }
                                if ui.button("Umbenennen").clicked() { acts.push(Act::Dialog(Dialog::Rename(i.id.clone(), i.name.clone()))); close(ui); }
                                if ui.button("Ordner öffnen").clicked() { acts.push(Act::Folder(i.id.clone())); close(ui); }
                                ui.separator();
                                ui.label(RichText::new("GRUPPE").font(display(10.0)).color(pal.muted));
                                if i.group.is_some() && ui.button("Keine Gruppe").clicked() { acts.push(Act::SetGroup(i.id.clone(), None)); close(ui); }
                                for g in &groups { if i.group.as_ref() != Some(&g.id) && ui.button(&g.name).clicked() { acts.push(Act::SetGroup(i.id.clone(), Some(g.id.clone()))); close(ui); } }
                                if !i.builtin {
                                    ui.separator();
                                    if ui.button(RichText::new("Löschen").color(pal.err_text)).clicked() { acts.push(Act::Dialog(Dialog::DeleteInstance(i.id.clone()))); close(ui); }
                                }
                            });
                        }
                    });
                    ui.add_space(gap - 8.0);
                }
                ui.add_space(14.0);
            }
            ui.add_space(20.0);
        });

        for a in acts {
            let r = match a {
                Act::Open(id) => { self.open_detail(ctx, &id); ctx.request_repaint(); Ok(()) }
                Act::Select(id) => self.store.select(&id),
                Act::Play(id) => { let _ = self.store.select(&id); self.start(ctx, &id); Ok(()) }
                Act::Folder(id) => self.store.dir(&id).map(|d| open_path(&d)),
                Act::SetGroup(id, g) => self.store.set_group(&id, g.as_deref()),
                Act::Dialog(mut d) => {
                    if matches!(d, Dialog::NewInstance) {
                        self.new_name.clear();
                        if self.mc_versions.is_empty() && !self.mc_loading {
                            self.mc_loading = true;
                            let (tx, c) = (self.tx.clone(), ctx.clone());
                            std::thread::spawn(move || { let v = mojang::release_versions().unwrap_or_default(); let _ = tx.send(Msg::McVersions(v)); c.request_repaint(); });
                        }
                    }
                    if let Dialog::NewGroup(n) = &mut d {
                        if n.is_empty() { *n = format!("Gruppe {}", self.store.data.groups.len() + 1); }
                        self.ng_sel.clear(); self.ng_q.clear();
                    }
                    self.dlg_first = true;
                    self.dialog = Some(d);
                    Ok(())
                }
                Act::PlayRecent(id, server, target) => {
                    let _ = self.store.select(&id);
                    if server { self.quick_server = Some(target); } else { self.quick_world = Some(target); }
                    self.start(ctx, &id);
                    Ok(())
                }
                Act::ToggleGroup(k) => { if !self.collapsed.remove(&k) { self.collapsed.insert(k); } Ok(()) }
            };
            if let Err(e) = r { self.say(e.to_string(), true); }
        }
    }

    #[allow(dead_code)]
    fn page_placeholder(&mut self, ui: &mut egui::Ui, title: &str, text: &str) {
        let pal = self.pal.clone();
        ui.add_space(30.0);
        ui::heading(ui, &pal, title);
        ui.add_space(14.0);
        ui::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).font(body(20.0)).color(pal.text2));
        });
    }

    fn save_prefs(&mut self, ctx: &egui::Context) {
        self.prefs.save();
        if ui::font_kind(&self.prefs.font) != ui::FONT_KIND.load(Ordering::Relaxed) { setup_fonts(ctx, &self.prefs.font); }
        let key = format!("{}|{}", self.prefs.theme, self.prefs.accent);
        if key != self.theme_key {
            self.theme_key = key;
            self.pal = self.prefs.palette();
            apply_visuals(ctx, &self.pal);
        }
    }

    fn page_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        ui::edge_scroll(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            ui.add_space(24.0);
            let w = ui.available_width().min(1000.0);
            let panel_h = self.settings_h.max(520.0);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                egui::Frame::none().fill(pal.glass).stroke(Stroke::new(1.0_f32, pal.line())).rounding(Rounding::same(12.0)).show(ui, |ui| {
                    ui.set_width(w - 2.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
                        // linke Auswahl
                        ui.allocate_ui_with_layout(vec2(250.0, panel_h), Layout::top_down(Align::Min), |ui| {
                            ui.set_min_size(vec2(250.0, panel_h));
                            let nav = ui.max_rect();
                            // Fußzeile unten links: Trennstrich, Name, Version
                            let os = match std::env::consts::OS { "windows" => "Windows", "macos" => "macOS", "linux" => "Linux", o => o };
                            ui.painter().line_segment([pos2(nav.left() + 15.0, nav.bottom() - 74.0), pos2(nav.right() - 15.0, nav.bottom() - 74.0)], Stroke::new(1.0_f32, pal.line()));
                            ui.painter().text(pos2(nav.left() + 21.0, nav.bottom() - 49.0), Align2::LEFT_CENTER, "CrafterClient", body(20.0), pal.text);
                            ui.painter().text(pos2(nav.left() + 21.0, nav.bottom() - 27.0), Align2::LEFT_CENTER, format!("v{} · {os}", config::LAUNCHER_VERSION), body(17.0), pal.muted);
                            ui.add_space(22.0);
                            let item = |ui: &mut egui::Ui, this: &mut Self, s: Sec, ic: Icon, label: &str| {
                                let (rect, resp) = ui.allocate_exact_size(vec2(250.0, 42.0), Sense::click());
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                let on = this.sec == s;
                                let r = rect.shrink2(vec2(15.0, 0.0));
                                if on { ui.painter().rect(r, Rounding::same(8.0), crate::theme::with_alpha(pal.green.r(), pal.green.g(), pal.green.b(), 46), Stroke::new(1.0_f32, crate::theme::with_alpha(pal.green.r(), pal.green.g(), pal.green.b(), 90))); }
                                else if resp.hovered() { ui.painter().rect_filled(r, Rounding::same(8.0), pal.ov(0.06)); }
                                let col = if on { pal.accent_text } else { pal.text };
                                ui::icon(ui.painter(), ic, Rect::from_center_size(r.left_center() + vec2(24.0, 0.0), vec2(22.0, 22.0)), col);
                                ui.painter().text(r.left_center() + vec2(48.0, 0.0), Align2::LEFT_CENTER, label, body(20.0), col);
                                if resp.clicked() { this.sec = s; }
                            };
                            let cap = |ui: &mut egui::Ui, t: &str| { ui.add_space(4.0); ui.horizontal(|ui| { ui.add_space(21.0); ui.label(RichText::new(t).font(display(10.0)).color(pal.muted)); }); };
                            cap(ui, "ANZEIGE");
                            item(ui, self, Sec::Look, Icon::Brush, "Aussehen");
                            ui.add_space(8.0);
                            cap(ui, "SPIEL");
                            item(ui, self, Sec::Online, Icon::Globe, "Online & Konto");
                            item(ui, self, Sec::Ram, Icon::Chip, "Arbeitsspeicher");
                            item(ui, self, Sec::Client, Icon::Cube, "CrafterClient");
                            item(ui, self, Sec::Folder, Icon::Folder, "Spielordner");
                            ui.add_space(8.0);
                            cap(ui, "LAUNCHER");
                            item(ui, self, Sec::Update, Icon::Down, "Updates");
                        });
                        let (sep, _) = ui.allocate_exact_size(vec2(1.0, panel_h), Sense::hover());
                        ui.painter().rect_filled(sep, 0.0, pal.line());
                        let content = ui.vertical(|ui| {
                            ui.set_width(w - 2.0 - 252.0);
                            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
                            egui::Frame::none().inner_margin(egui::Margin::same(26.0)).show(ui, |ui| {
                                ui.set_width(w - 2.0 - 252.0 - 52.0);
                                match self.sec {
                                    Sec::Look => self.settings_look(ui, ctx),
                                    Sec::Online => self.settings_online(ui),
                                    Sec::Ram => self.settings_ram(ui),
                                    Sec::Client => self.settings_client(ui),
                                    Sec::Folder => self.settings_folder(ui),
                                    Sec::Update => self.settings_update(ui, ctx),
                                }
                            });
                        });
                        let h = content.response.rect.height();
                        if (h - self.settings_h).abs() > 0.5 { self.settings_h = h; ui.ctx().request_repaint(); }
                    });
                });
            });
            ui.add_space(30.0);
        });
    }

    /// Seitentitel + Hinweistext wie im Original (.set-title / .hint)
    fn set_head(&self, ui: &mut egui::Ui, title: &str, hint: &str) {
        ui.label(RichText::new(title).font(body(30.0)).color(self.pal.text));
        if !hint.is_empty() { ui.add(egui::Label::new(RichText::new(hint).font(body(19.0)).color(self.pal.muted)).wrap(true)); }
        ui.add_space(4.0);
    }

    /// Karte der Einstellungsseiten (.card)
    fn set_card(&self) -> egui::Frame {
        egui::Frame::none().fill(self.pal.card()).stroke(Stroke::new(1.0_f32, self.pal.line()))
            .rounding(Rounding::same(12.0)).inner_margin(egui::Margin::symmetric(18.0, 16.0))
    }

    fn settings_ram(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal.clone();
        self.set_head(ui, "Arbeitsspeicher", "Wie viel Speicher Minecraft beim Start bekommt. Mehr hilft bei vielen Mods, zu viel kann den PC ausbremsen.");
        self.set_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            let mb = self.settings.ram_mb;
            let gb = if mb % 1024 == 0 { format!("{} GB", mb / 1024) } else { format!("{:.1} GB", mb as f32 / 1024.0).replace('.', ",") };
            ui.horizontal(|ui| {
                ui.label(RichText::new("ARBEITSSPEICHER").font(body(19.0)).color(pal.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(gb).font(body(21.0)).color(pal.text));
                });
            });
            ui::slider(ui, &pal, &mut self.settings.ram_mb, 2048, 16384, 512);
        });
    }

    fn settings_client(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal.clone();
        self.set_head(ui, "CrafterClient", "Die Datei des CrafterClients, die beim Start in die Instanz gelegt wird.");
        self.set_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.label(RichText::new("CRAFTERCLIENT-DATEI").font(body(19.0)).color(pal.muted));
            ui.horizontal(|ui| {
                let w = ui.available_width() - 150.0 - ui.spacing().item_spacing.x;
                let mut shown = self.settings.client_jar.clone();
                ui.add_sized([w.max(100.0), 40.0], egui::TextEdit::singleline(&mut shown).hint_text(RichText::new("Noch keine Datei gewählt").color(pal.muted)).interactive(false).margin(vec2(12.0, 8.0)));
                if ui::pill_button(ui, &pal, "AUSWÄHLEN", vec2(150.0, 40.0), 12.0).clicked() {
                    if let Some(f) = rfd::FileDialog::new().set_title("CrafterClient-Datei auswählen").add_filter("Jar", &["jar"]).pick_file() {
                        self.settings.client_jar = f.to_string_lossy().into();
                    }
                }
            });
        });
    }

    fn settings_folder(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal.clone();
        self.set_head(ui, "Spielordner", "Minecraft, Java und deine Instanzen liegen in diesem Ordner.");
        self.set_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new("Ordner im Explorer öffnen").font(body(19.0)).color(pal.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::pill_button(ui, &pal, "ÖFFNEN", vec2(110.0, 40.0), 12.0).clicked() { open_path(&paths::game_dir()); }
                });
            });
        });
    }

    fn settings_update(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        self.set_head(ui, "Updates", "Der Launcher sucht beim Start nach einer neuen Version und fragt, bevor er sie installiert.");
        self.set_card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.horizontal(|ui| {
                ui::toggle(ui, &pal, &mut self.settings.auto_update);
                ui.label("Automatisch nach Updates suchen und herunterladen");
            });
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
                let state = if self.pending_update.is_some() { "Update ist bereit.".to_string() }
                    else if self.update_busy { "Suche läuft …".to_string() }
                    else { format!("Installierte Version: v{}", config::LAUNCHER_VERSION) };
                ui.label(RichText::new(state).font(body(19.0)).color(pal.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if self.pending_update.is_some() {
                        if ui::pill_button(ui, &pal, "INSTALLIEREN", vec2(150.0, 40.0), 12.0).clicked() { self.update_choice = Some(true); }
                    } else if ui::pill_button(ui, &pal, "JETZT PRÜFEN", vec2(150.0, 40.0), 12.0).clicked() { self.start_update_check(ctx, true); }
                });
            });
        });
    }

    fn settings_online(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal.clone();
        let ctx = ui.ctx().clone();
        ui.label(RichText::new("Online & Konto").font(body(30.0)));
        ui.label(RichText::new("Mit einem Microsoft-Konto kannst du auf Online-Servern spielen. Ohne Konto startet Minecraft offline.").color(pal.muted));
        ui.add_space(8.0);
        let mut act = None;
        let active = self.acc.active_account().cloned();
        ui::card(&pal).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                match &active {
                    Some(a) => {
                        if let Some(t) = self.account_tex.get(&a.uuid) {
                            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                            ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&a.name).font(body(24.0)));
                            let online = self.vault.has(&a.uuid);
                            ui.label(RichText::new(if online { "Online-Anmeldung gespeichert" } else { "Keine Online-Anmeldung gespeichert – bitte neu anmelden" })
                                .font(body(17.0)).color(if online { pal.accent_text } else { pal.err_text }));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui::pill_button(ui, &pal, "ABMELDEN", vec2(140.0, 36.0), 12.0).clicked() { act = Some(AccAct::Logout); }
                            if ui::pill_button(ui, &pal, "+  KONTO", vec2(120.0, 36.0), 12.0).clicked() { act = Some(AccAct::Add); }
                        });
                    }
                    None => {
                        ui.label(RichText::new("Nicht angemeldet").font(body(22.0)).color(pal.muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui::green_button(ui, &pal, "MIT MICROSOFT ANMELDEN", vec2(270.0, 38.0), 12.0, true).clicked() { act = Some(AccAct::Add); }
                        });
                    }
                }
            });
        });
        if let Some(a) = act { self.account_action(&ctx, a); }
        if !self.vault.available() {
            ui.label(RichText::new("Auf diesem System können Anmeldedaten nicht sicher gespeichert werden (nur Windows). Online-Spiel ist hier nicht möglich.").font(body(17.0)).color(pal.err_text));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Spielername (offline)");
            ui.add(egui::TextEdit::singleline(&mut self.settings.player_name).desired_width(220.0));
        });
        ui.horizontal(|ui| {
            ui::toggle(ui, &pal, &mut self.settings.online_mode);
            ui.label("Online-Modus (beim Start mit dem Microsoft-Konto anmelden)");
        });
        ui.horizontal(|ui| {
            ui::toggle(ui, &pal, &mut self.settings.upload_skin);
            ui.label("Skin hochladen");
        });
    }

    fn settings_look(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let pal = self.pal.clone();
        ui.label(RichText::new("Theme").font(body(30.0)));
        ui.label(RichText::new("Wähle die Farben des ganzen Launchers: Standard (grau/schwarz), Hell, Grün, Rot und mehr. Mit „Eigene Farbe“ suchst du dir selbst eine aus.").color(pal.muted));
        ui.add_space(6.0);

        let mut ids: Vec<(String, String)> = theme::presets().iter().map(|(i, n)| (i.to_string(), n.to_string())).collect();
        ids.push(("custom".into(), "Eigene Farbe".into()));
        let gap = 12.0;
        let cw = (ui.available_width() - gap * 3.0) / 4.0;
        let mut changed = false;
        for row in ids.chunks(4) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (id, name) in row {
                    let p = theme::palette(id, &self.prefs.accent);
                    let (rect, resp) = ui.allocate_exact_size(vec2(cw, 132.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    let sel = &self.prefs.theme == id;
                    let pv = Rect::from_min_size(rect.min, vec2(rect.width(), 90.0));
                    let pt = ui.painter();
                    pt.rect_filled(rect, Rounding::same(10.0), pal.ov(0.05));
                    // Mini-Vorschau
                    pt.rect_filled(pv, Rounding { nw: 10.0, ne: 10.0, sw: 0.0, se: 0.0 }, p.bg);
                    pt.rect_filled(Rect::from_min_size(pv.min, vec2(26.0, pv.height())), Rounding { nw: 10.0, ..Default::default() }, p.glass);
                    for k in 0..3 { pt.rect_filled(Rect::from_min_size(pv.min + vec2(8.0, 14.0 + k as f32 * 9.0), vec2(10.0, 3.0)), 1.0, p.muted); }
                    pt.rect_filled(Rect::from_min_size(pv.min + vec2(34.0, 6.0), vec2(40.0, 3.0)), 1.0, p.text2);
                    pt.rect_filled(Rect::from_center_size(pv.center() + vec2(-14.0, -8.0), vec2(36.0, 22.0)), 3.0, crate::theme::with_alpha(p.text2.r(), p.text2.g(), p.text2.b(), 190));
                    pt.rect_filled(Rect::from_center_size(pv.center() + vec2(-14.0, 22.0), vec2(40.0, 10.0)), 3.0, p.green);
                    pt.rect_filled(Rect::from_min_size(pv.right_top() + vec2(-34.0, 12.0), vec2(26.0, 3.0)), 1.0, p.muted);
                    pt.rect_filled(Rect::from_min_size(pv.right_top() + vec2(-34.0, 20.0), vec2(20.0, 3.0)), 1.0, p.muted);
                    pt.rect_filled(Rect::from_min_size(pv.right_bottom() + vec2(-30.0, -14.0), vec2(16.0, 3.0)), 1.0, p.green);
                    // Beschriftung + Radio
                    let cy = rect.top() + if id == "custom" { 112.0 } else { 111.0 };
                    pt.circle_stroke(pos2(rect.left() + 20.0, cy), 8.0, Stroke::new(1.6_f32, if sel { pal.green } else { pal.muted }));
                    if sel { pt.circle_filled(pos2(rect.left() + 20.0, cy), 4.5, pal.green); }
                    pt.text(pos2(rect.left() + 38.0, cy), Align2::LEFT_CENTER, if id == "custom" { "Eigene\nFarbe" } else { name }, body(19.0), pal.text);
                    pt.rect_stroke(rect, Rounding::same(10.0), Stroke::new(if sel { 1.6_f32 } else { 1.0_f32 }, if sel { pal.green } else { pal.line() }));
                    if id == "custom" {
                        let mut rgb = { let t = self.prefs.accent.trim_start_matches('#'); let n = u32::from_str_radix(t, 16).unwrap_or(0x3c7bff); [(n >> 16) as u8, (n >> 8) as u8, n as u8] };
                        let sw = if cw < 150.0 { Rect::from_center_size(pos2(rect.right() - 24.0, rect.top() + 76.0), vec2(30.0, 18.0)) } else { Rect::from_center_size(pos2(rect.right() - 28.0, cy), vec2(34.0, 22.0)) };
                        if ui.put(sw, |ui: &mut egui::Ui| ui.color_edit_button_srgb(&mut rgb)).changed() {
                            self.prefs.accent = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                            self.prefs.theme = "custom".into();
                            changed = true;
                        }
                    }
                    if resp.clicked() && &self.prefs.theme != id { self.prefs.theme = id.clone(); changed = true; }
                }
            });
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Hintergrund").font(body(30.0)));
        ui.label(RichText::new("Wähle den Hintergrund des Launchers. Die Effekte laufen im Hintergrund und kosten nur wenig Leistung.").color(pal.muted));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (id, name) in [("default", "Standard"), ("stars", "Sterne"), ("matrix", "Matrix"), ("grid", "Gitter")] {
                let (rect, resp) = ui.allocate_exact_size(vec2(cw, 132.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let sel = self.prefs.bg == id;
                let pv = Rect::from_min_size(rect.min, vec2(rect.width(), 90.0));
                ui.painter().rect_filled(rect, Rounding::same(10.0), pal.ov(0.05));
                if let Some((_, fxp)) = self.bg_prev.iter_mut().find(|(k, _)| *k == id) {
                    if resp.hovered() {
                        let dt = ui.ctx().input(|i| i.unstable_dt).clamp(0.0, 0.1);
                        fxp.update(dt, crate::fx::PREVIEW_SIZE, id);
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                    }
                    fxp.draw(ui.painter(), pv, &pal, id, Rounding { nw: 10.0, ne: 10.0, sw: 0.0, se: 0.0 });
                }
                let cy = rect.top() + 111.0;
                ui.painter().circle_stroke(pos2(rect.left() + 20.0, cy), 8.0, Stroke::new(1.6_f32, if sel { pal.green } else { pal.muted }));
                if sel { ui.painter().circle_filled(pos2(rect.left() + 20.0, cy), 4.5, pal.green); }
                ui.painter().text(pos2(rect.left() + 38.0, cy), Align2::LEFT_CENTER, name, body(19.0), pal.text);
                ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(if sel { 1.6_f32 } else { 1.0_f32 }, if sel { pal.green } else { pal.line() }));
                if resp.clicked() { self.prefs.bg = id.into(); changed = true; }
            }
        });

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Schrift").font(body(30.0)));
        ui.label(RichText::new("Wähle die Schrift des Launchers: die Pixel-Schrift (Standard), eine klare, moderne Schrift oder die Minecraft-Schrift.").color(pal.muted));
        ui.add_space(6.0);
        // Die Schriften stehen untereinander, jede als breite Karte mit Vorschau
        for (id, name, sample) in [("pixel", "Pixel (Standard)", "Pixel-Schrift"), ("modern", "Modern", "Moderne Schrift"), ("minecraft", "Minecraft", "Minecraft-Schrift")] {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 86.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let sel = self.prefs.font == id;
            let p = ui.painter();
            p.rect_filled(rect, Rounding::same(10.0), pal.ov(0.05));
            // Vorschau in der jeweiligen Schrift
            let (hf, bf) = match id {
                "modern" => (FontId::new(15.0, FontFamily::Name("modern-bold".into())), FontId::new(14.0, FontFamily::Name("modern".into()))),
                "minecraft" => (FontId::new(15.0, FontFamily::Name("minecraft-bold".into())), FontId::new(13.0, FontFamily::Name("minecraft".into()))),
                _ => (FontId::new(13.0, FontFamily::Name("pixel-bold".into())), FontId::new(21.0, FontFamily::Name("pixel".into()))),
            };
            p.text(rect.left_top() + vec2(20.0, 24.0), Align2::LEFT_CENTER, if id == "modern" { sample.to_string() } else { sample.to_uppercase() }, hf, pal.text);
            p.text(rect.left_top() + vec2(20.0, 48.0), Align2::LEFT_CENTER, "Das schnelle Spiel am Morgen 0123", bf, pal.muted);
            let cy = rect.bottom() - 17.0;
            p.circle_stroke(pos2(rect.left() + 28.0, cy), 7.0, Stroke::new(1.6_f32, if sel { pal.green } else { pal.muted }));
            if sel { p.circle_filled(pos2(rect.left() + 28.0, cy), 4.0, pal.green); }
            p.text(pos2(rect.left() + 44.0, cy), Align2::LEFT_CENTER, name, body(19.0), pal.text);
            p.rect_stroke(rect, Rounding::same(10.0), Stroke::new(if sel { 1.6_f32 } else { 1.0_f32 }, if sel { pal.green } else { pal.line() }));
            if resp.clicked() && !sel { self.prefs.font = id.into(); changed = true; }
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Startseite").font(body(30.0)));
        ui.horizontal(|ui| {
            if ui::toggle(ui, &pal, &mut self.prefs.skin_render).changed() { changed = true; }
            ui.vertical(|ui| {
                ui.label(RichText::new("Skin-Render").font(body(21.0)));
                ui.label(RichText::new("Zeigt deinen Skin als 3D-Figur auf der Startseite statt des Logos. Ziehen mit der Maus dreht die Figur.").color(pal.muted));
            });
        });
        ui.horizontal(|ui| {
            if ui::toggle(ui, &pal, &mut self.prefs.skin_anim).changed() { changed = true; }
            ui.label(RichText::new("Skin-Animation").font(body(21.0)));
        });
        if changed { self.save_prefs(ctx); }
    }

    /// „Verarbeitung …“-Hinweis rechts oben mit sich drehendem Kreis, solange eine Anmeldung läuft.
    /// Das Kreuz bricht die Anmeldung ab.
    fn login_toast(&mut self, ctx: &egui::Context) {
        if self.login.is_none() { ctx.animate_bool_with_time(egui::Id::new("login-toast-in"), false, 0.0); return; }
        let pal = self.pal.clone();
        let mut cancel = false;
        // Einblenden: kurz hineingleiten
        let t = ctx.animate_bool_with_time(egui::Id::new("login-toast-in"), true, 0.25);
        egui::Area::new(egui::Id::new("login-toast")).order(egui::Order::Tooltip)
            .fixed_pos(pos2(ctx.screen_rect().right() - 300.0 + (1.0 - t) * 320.0, ctx.screen_rect().top() + 163.0)).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(300.0, 58.0), Sense::hover());
            let p = ui.painter();
            // bündig am rechten Rand des Launchers: nur links abgerundet
            p.rect(rect, Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 }, pal.surface, Stroke::new(1.0_f32, pal.ov(0.28)));
            // Spinner: blasser Ring + grüner, kreisender Bogen
            let c = pos2(rect.left() + 32.0, rect.center().y);
            let r = 11.0_f32;
            p.circle_stroke(c, r, Stroke::new(3.0_f32, pal.ov(0.12)));
            let time = ctx.input(|i| i.time) as f32;
            let start = time * 6.0;
            let pts: Vec<Pos2> = (0..=28).map(|k| {
                let a = start + (k as f32 / 28.0) * 4.4;
                c + vec2(a.cos(), a.sin()) * r
            }).collect();
            p.add(egui::Shape::line(pts, Stroke::new(3.0_f32, pal.green)));
            p.text(pos2(rect.left() + 58.0, rect.center().y - 9.0), Align2::LEFT_CENTER, "VERARBEITUNG …", display_bold(12.0), pal.text);
            p.text(pos2(rect.left() + 58.0, rect.center().y + 11.0), Align2::LEFT_CENTER, "Anmeldung bei Microsoft läuft", body(17.0), pal.muted);
            let xr = Rect::from_center_size(pos2(rect.right() - 22.0, rect.center().y), vec2(24.0, 24.0));
            let xresp = ui.interact(xr, egui::Id::new("login-toast-x"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            ui::icon(ui.painter(), Icon::Close, xr.shrink(5.0), if xresp.hovered() { pal.text } else { pal.muted });
            if xresp.clicked() { cancel = true; }
        });
        if cancel { self.cancel_login(); }
        ctx.request_repaint(); // der Kreis dreht sich
    }

    /// Hinweis rechts oben zu „Update All“: erst „VERARBEITUNG …“ mit drehendem Kreis, danach das Ergebnis
    /// (z. B. „3 Mods aktualisiert.“) – beides bündig am rechten Rand, wie bei der Microsoft-Anmeldung.
    fn mod_update_toast(&mut self, ctx: &egui::Context) {
        const SHOW_SECS: f32 = 6.0;
        // was soll gerade angezeigt werden? (Titel, Text, Fehler?, läuft noch?)
        let running = self.mod_update.clone().map(|(_, text)| (text, false, true));
        let done = self.mod_update_done.as_ref().and_then(|(text, err, at)| {
            if at.elapsed().as_secs_f32() < SHOW_SECS { Some((text.clone(), *err, false)) } else { None }
        });
        if running.is_some() { self.mod_update_done = None; }
        let shown = running.or(done);
        let visible = shown.is_some();
        let t = ctx.animate_bool_with_time(egui::Id::new("modupd-toast-in"), visible, 0.25);
        let Some((text, err, busy)) = shown else {
            if t > 0.0 { ctx.request_repaint(); }
            return;
        };
        let pal = self.pal.clone();
        // liegt die Anmeldung auch gerade oben, rutscht dieser Hinweis darunter
        let y = ctx.screen_rect().top() + 163.0 + if self.login.is_some() { 70.0 } else { 0.0 };
        // Breite an den Text anpassen (mindestens 300, höchstens 440)
        let tg = ctx.fonts(|f| f.layout_no_wrap(text.clone(), body(17.0), pal.muted));
        let w = (tg.size().x + 58.0 + 20.0).clamp(300.0, 440.0);
        egui::Area::new(egui::Id::new("modupd-toast")).order(egui::Order::Tooltip)
            .fixed_pos(pos2(ctx.screen_rect().right() - w + (1.0 - t) * (w + 20.0), y)).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(w, 58.0), Sense::hover());
            let p = ui.painter();
            p.rect(rect, Rounding { nw: 10.0, sw: 10.0, ne: 0.0, se: 0.0 }, pal.surface, Stroke::new(1.0_f32, pal.ov(0.28)));
            let c = pos2(rect.left() + 32.0, rect.center().y);
            let title;
            if busy {
                let r = 11.0_f32;
                p.circle_stroke(c, r, Stroke::new(3.0_f32, pal.ov(0.12)));
                let start = ctx.input(|i| i.time) as f32 * 6.0;
                let pts: Vec<Pos2> = (0..=28).map(|k| { let a = start + (k as f32 / 28.0) * 4.4; c + vec2(a.cos(), a.sin()) * r }).collect();
                p.add(egui::Shape::line(pts, Stroke::new(3.0_f32, pal.green)));
                title = "VERARBEITUNG …";
            } else {
                let col = if err { pal.err_text } else { pal.green };
                p.circle_stroke(c, 11.0, Stroke::new(3.0_f32, col.gamma_multiply(0.35)));
                ui::icon(p, if err { Icon::Close } else { Icon::Check }, Rect::from_center_size(c, vec2(18.0, 18.0)), col);
                title = if err { "FEHLGESCHLAGEN" } else { "FERTIG" };
            }
            p.text(pos2(rect.left() + 58.0, rect.center().y - 9.0), Align2::LEFT_CENTER, title, display_bold(12.0), pal.text);
            p.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.right() - 10.0, rect.bottom())))
                .text(pos2(rect.left() + 58.0, rect.center().y + 11.0), Align2::LEFT_CENTER, text, body(17.0), if err && !busy { pal.err_text } else { pal.muted });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(if busy { 16 } else { 250 }));
    }

    fn mc_list(&self) -> Vec<String> {
        let mut v = self.mc_versions.clone();
        if !v.iter().any(|x| x == config::MC_VERSION) { v.insert(0, config::MC_VERSION.to_string()); }
        v
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.login_toast(ctx);
        self.mod_update_toast(ctx);
        let pal = self.pal.clone();
        let Some(d) = self.dialog.take() else { return };
        let mut keep: Option<Dialog> = None;
        let first = self.dlg_first;
        let title = match &d {
            Dialog::NewInstance => "Neue Instanz", Dialog::Rename(..) => "Instanz umbenennen",
            Dialog::NewGroup(_) => "Neue Gruppe", Dialog::RenameGroup(_, n) if n.is_empty() => "Gruppe löschen?",
            Dialog::RenameGroup(..) => "Gruppe umbenennen", Dialog::DeleteInstance(_) => "Instanz löschen?",
            Dialog::DeleteContent(k, ..) => match k { Kind::Mod => "Mod entfernen?", Kind::ResourcePack => "Resource Pack entfernen?", Kind::Shader => "Shader entfernen?" },
            Dialog::DeleteWorld(..) => "Welt löschen?",
            Dialog::PickGroup(_) => "Gruppe ändern", Dialog::PickWorld(..) => "Data Pack installieren",
        };
        let (width, closable) = match &d { Dialog::NewGroup(_) => (640.0, true), Dialog::NewInstance => (480.0, true), _ => (470.0, false) };
        let btn = |ui: &mut egui::Ui, pal: &Palette, text: &str, w: f32| ui::pill_button(ui, pal, text, vec2(w, 40.0), 12.0).clicked();
        let (_, closed) = ui::modal(ctx, &pal, title, width, closable, |ui| {
            let w = ui.available_width();
            match d {
                Dialog::NewInstance => {
                    ui::caps_label(ui, &pal, "NAME");
                    ui::field(ui, &pal, "ni-name", &mut self.new_name, "z. B. Survival", w, None, false);
                    ui.add_space(14.0);
                    ui::caps_label(ui, &pal, "MINECRAFT-VERSION");
                    let list = self.mc_list();
                    let sel = list.iter().position(|v| *v == self.new_mc).unwrap_or(0);
                    let cur = self.new_mc.clone();
                    if let Some(i) = ui::combo(ui, &pal, "ni-mc", w, 40.0, &cur, &list, sel) { self.new_mc = list[i].clone(); }
                    ui.add_space(14.0);
                    ui::checkbox(ui, &pal, &mut self.new_client, "CrafterClient einbinden");
                    ui.add_space(22.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| {
                        ok = ui::green_button(ui, &pal, "ERSTELLEN", vec2(134.0, 40.0), 12.0, true).clicked();
                        cancel = btn(ui, &pal, "ABBRECHEN", 142.0);
                    });
                    if ok {
                        match self.store.create(&self.new_name, &self.new_mc, self.new_client) {
                            Ok(i) => self.say(format!("Instanz „{}“ erstellt.", i.name), false),
                            Err(e) => { self.say(e.to_string(), true); keep = Some(Dialog::NewInstance); }
                        }
                    } else if !cancel { keep = Some(Dialog::NewInstance); }
                }
                Dialog::Rename(id, mut name) => {
                    ui::caps_label(ui, &pal, "NAME");
                    ui::field(ui, &pal, "rn-name", &mut name, "Name", w, None, first);
                    ui.add_space(22.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::green_button(ui, &pal, "SPEICHERN", vec2(134.0, 40.0), 12.0, true).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { if let Err(e) = self.store.rename(&id, &name) { self.say(e.to_string(), true); keep = Some(Dialog::Rename(id, name)); } }
                    else if !cancel { keep = Some(Dialog::Rename(id, name)); }
                }
                Dialog::NewGroup(mut name) => {
                    ui::caps_label(ui, &pal, "GRUPPENNAME");
                    ui::field(ui, &pal, "ng-name", &mut name, "Gruppenname", w, None, first);
                    ui.add_space(18.0);
                    ui::divider_full(ui, &pal);
                    ui.add_space(14.0);
                    ui::field(ui, &pal, "ng-q", &mut self.ng_q, "Instanz suchen", w, Some(Icon::Search), false);
                    ui.add_space(8.0);
                    let q = self.ng_q.to_lowercase();
                    let mut insts: Vec<Instance> = self.store.data.list.iter().filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q)).cloned().collect();
                    insts.sort_by_key(|i| i.name.to_lowercase());
                    egui::ScrollArea::vertical().id_source("ng-list").max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        if insts.is_empty() { ui.label(RichText::new("Keine Instanz gefunden.").font(body(16.0)).color(pal.muted)); }
                        for i in &insts {
                            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                            let tile = Rect::from_min_size(row.left_top() + vec2(0.0, 3.0), vec2(44.0, 44.0));
                            ui.painter().rect(tile, Rounding::same(10.0), pal.ov(0.05), Stroke::new(1.0_f32, pal.line()));
                            self.draw_inst_icon(ui.painter(), tile.shrink(if i.crafter_client { 5.0 } else { 11.0 }), i.crafter_client);
                            let br = Rect::from_min_size(pos2(row.right() - 136.0 - 18.0, row.center().y - 18.0), vec2(136.0, 36.0));
                            let tp = ui.painter().with_clip_rect(Rect::from_min_max(pos2(tile.right() + 14.0, row.top()), pos2(br.left() - 8.0, row.bottom())));
                            tp.text(pos2(tile.right() + 14.0, row.center().y), Align2::LEFT_CENTER, &i.name, body(19.0), pal.text);
                            let added = self.ng_sel.contains(&i.id);
                            let mut cui = ui.child_ui(br, egui::Layout::left_to_right(Align::Center));
                            let clicked = if added { ui::green_button(&mut cui, &pal, "HINZUGEFÜGT", br.size(), 11.0, true).clicked() } else { ui::pill_button(&mut cui, &pal, "HINZUFÜGEN", br.size(), 11.0).clicked() };
                            if clicked { if added { self.ng_sel.retain(|x| x != &i.id); } else { self.ng_sel.push(i.id.clone()); } }
                        }
                    });
                    ui.add_space(14.0);
                    ui::divider_full(ui, &pal);
                    ui.add_space(18.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::green_button(ui, &pal, "GRUPPE ERSTELLEN", vec2(212.0, 40.0), 12.0, true).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { if let Err(e) = self.store.create_group(&name, &self.ng_sel) { self.say(e.to_string(), true); keep = Some(Dialog::NewGroup(name)); } }
                    else if !cancel { keep = Some(Dialog::NewGroup(name)); }
                }
                Dialog::RenameGroup(id, mut name) if name.is_empty() => {
                    let _ = &mut name;
                    ui.label(RichText::new("Nur die Gruppe wird gelöscht, die Instanzen darin bleiben erhalten.").font(body(16.0)).color(pal.text));
                    ui.add_space(14.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::red_button(ui, &pal, "LÖSCHEN", vec2(118.0, 40.0), 12.0).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { if let Err(e) = self.store.delete_group(&id) { self.say(e.to_string(), true); } }
                    else if !cancel { keep = Some(Dialog::RenameGroup(id, name)); }
                }
                Dialog::RenameGroup(id, mut name) => {
                    ui::caps_label(ui, &pal, "GRUPPENNAME");
                    ui::field(ui, &pal, "rg-name", &mut name, "Gruppenname", w, None, first);
                    ui.add_space(22.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::green_button(ui, &pal, "SPEICHERN", vec2(134.0, 40.0), 12.0, true).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { if let Err(e) = self.store.rename_group(&id, &name) { self.say(e.to_string(), true); keep = Some(Dialog::RenameGroup(id, name)); } }
                    else if !cancel { keep = Some(Dialog::RenameGroup(id, name)); }
                }
                Dialog::PickGroup(id) => {
                    let cur = self.store.get(&id).and_then(|i| i.group.clone());
                    let groups = self.store.data.groups.clone();
                    if groups.is_empty() { ui.label(RichText::new("Es gibt noch keine Gruppen. Lege in der Instanzliste eine an.").font(body(16.0)).color(pal.text)); }
                    let mut picked: Option<Option<String>> = None;
                    if cur.is_some() && ui::pill_button(ui, &pal, "KEINE GRUPPE", vec2(w, 40.0), 12.0).clicked() { picked = Some(None); }
                    for g in &groups {
                        if cur.as_ref() != Some(&g.id) && ui::pill_button(ui, &pal, &g.name.to_uppercase(), vec2(w, 40.0), 12.0).clicked() { picked = Some(Some(g.id.clone())); }
                    }
                    ui.add_space(10.0);
                    let mut cancel = false;
                    ui::footer(ui, |ui| { cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    match picked {
                        Some(g) => { if let Err(e) = self.store.set_group(&id, g.as_deref()) { self.say(e.to_string(), true); } }
                        None => { if !cancel { keep = Some(Dialog::PickGroup(id)); } }
                    }
                }
                Dialog::PickWorld(hit, worlds, mut sel) => {
                    ui.label(RichText::new(format!("„{}“ wird in die ausgewählte Welt installiert:", hit.title)).font(body(16.0)).color(pal.text));
                    ui.add_space(8.0);
                    let names: Vec<String> = worlds.iter().map(|(_, n)| n.clone()).collect();
                    let cur = names[sel.min(names.len() - 1)].clone();
                    if let Some(i) = ui::combo(ui, &pal, "pickworld", w, 40.0, &cur, &names, sel.min(names.len() - 1)) { sel = i; }
                    ui.add_space(18.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::green_button(ui, &pal, "INSTALLIEREN", vec2(160.0, 40.0), 12.0, true).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { let wld = worlds[sel.min(worlds.len() - 1)].clone(); self.browse_install(ctx, &hit, Some(wld)); }
                    else if !cancel { keep = Some(Dialog::PickWorld(hit, worlds, sel)); }
                }
                Dialog::DeleteContent(kind, file, name) => {
                    ui.label(RichText::new(format!("„{name}“ wird aus dieser Instanz gelöscht.")).font(body(16.0)).color(pal.text));
                    ui.add_space(14.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::red_button(ui, &pal, "ENTFERNEN", vec2(140.0, 40.0), 12.0).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { self.detail_delete_content(kind, &file); }
                    else if !cancel { keep = Some(Dialog::DeleteContent(kind, file, name)); }
                }
                Dialog::DeleteWorld(folder, name) => {
                    ui.label(RichText::new(format!("„{name}“ wird endgültig gelöscht. Das lässt sich nicht rückgängig machen.")).font(body(16.0)).color(pal.text));
                    ui.add_space(14.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::red_button(ui, &pal, "LÖSCHEN", vec2(118.0, 40.0), 12.0).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok { self.detail_delete_world(&folder); }
                    else if !cancel { keep = Some(Dialog::DeleteWorld(folder, name)); }
                }
                Dialog::DeleteInstance(id) => {
                    let name = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
                    ui.label(RichText::new(format!("„{name}“ wird mit allen Welten, Mods und Einstellungen gelöscht. Das lässt sich nicht rückgängig machen.")).font(body(16.0)).color(pal.text));
                    ui.add_space(14.0);
                    let (mut ok, mut cancel) = (false, false);
                    ui::footer(ui, |ui| { ok = ui::red_button(ui, &pal, "LÖSCHEN", vec2(118.0, 40.0), 12.0).clicked(); cancel = btn(ui, &pal, "ABBRECHEN", 142.0); });
                    if ok {
                        if self.running.contains(&id) { self.say("Die Instanz läuft noch.", true); }
                        else if let Err(e) = self.store.remove(&id) { self.say(e.to_string(), true); }
                    } else if !cancel { keep = Some(Dialog::DeleteInstance(id)); }
                }
            }
        });
        self.dlg_first = false;
        self.dialog = if closed { None } else { keep };
    }
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 1.0] }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Launcher wird geschlossen: offenes Anmelde-Fenster mit schließen
        self.cancel_login();
        msauth::kill_login_window();
        self.presence.shutdown(); // Discord-Anzeige entfernen
    }

    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        // Lage des Launchers merken, damit sich das Anmelde-Fenster mittig darüber öffnet
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let ppp = ctx.pixels_per_point();
            if let Ok(mut g) = crate::weblogin::LAUNCHER_RECT.lock() {
                *g = Some([(r.min.x * ppp).round() as i32, (r.min.y * ppp).round() as i32, (r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32]);
            }
        }
        self.handle_msgs(ctx);
        self.try_install_update(ctx);
        // Einstellungen werden automatisch gespeichert (nicht, solange z. B. der Regler gezogen wird)
        if self.settings != self.settings_saved && !ctx.input(|i| i.pointer.any_down()) {
            match self.settings.save() {
                Ok(()) => self.settings_saved = self.settings.clone(),
                Err(e) => { self.settings_saved = self.settings.clone(); self.say(format!("Einstellungen nicht gespeichert: {e}"), true); }
            }
        }
        let screen = ctx.screen_rect();
        let now = ctx.input(|i| i.time);
        let dt = if self.last_time > 0.0 { ((now - self.last_time) as f32).clamp(0.0, 0.1) } else { 0.0 };
        self.last_time = now;
        // Minimiert: Effekt pausieren. Im Hintergrund (ohne Fokus) nur selten, im Vordergrund ~30 FPS statt jeder Bildschirmwiederholung.
        let (focused, minimized) = ctx.input(|i| { let v = i.viewport(); (v.focused.unwrap_or(true), v.minimized.unwrap_or(false)) });
        if !minimized { self.fx.update(dt, (screen.width(), screen.height()), &self.prefs.bg); }
        if Fx::animated(&self.prefs.bg) && !minimized {
            ctx.request_repaint_after(std::time::Duration::from_millis(if focused { 33 } else { 100 }));
        }
        else if !self.running.is_empty() || !self.starting.is_empty() { ctx.request_repaint_after(std::time::Duration::from_millis(500)); }

        // Hintergrund hinter allen Panels
        self.fx.draw(&ctx.layer_painter(egui::LayerId::background()), screen, &self.pal, &self.prefs.bg, Rounding::ZERO);

        self.sidebar(ctx);
        self.topbar(ctx);
        self.news_panel(ctx);
        egui::CentralPanel::default().frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(40.0, 0.0))).show(ctx, |ui| {
            match self.tab {
                Tab::Play => self.page_play(ui, ctx),
                Tab::Instances => if self.browse.is_some() { self.page_browse(ui, ctx) } else if self.detail.is_some() { self.page_detail(ui, ctx) } else { self.page_instances(ui, ctx) },
                Tab::Skins => self.page_skins(ui, ctx),
                Tab::Cosmetics => self.page_cosmetics(ui, ctx),
                Tab::Settings => self.page_settings(ui, ctx),
            }
        });
        self.dialogs(ctx);

        if let Some((text, err, t)) = &self.toast {
            if t.elapsed().as_secs() < 8 {
                let (text, err) = (text.clone(), *err);
                egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_BOTTOM, [0.0, -20.0]).show(ctx, |ui| {
                    ui::card(&self.pal).show(ui, |ui| { ui.label(RichText::new(text).font(body(19.0)).color(if err { self.pal.err_text } else { self.pal.accent_text })); });
                });
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;
    #[test]
    fn all_fonts_lay_out() {
        for f in ["pixel", "modern", "minecraft"] {
            let ctx = egui::Context::default();
            setup_fonts(&ctx, f);
            let _ = ctx.run(Default::default(), |ctx| {
                for id in [body(20.0), ui::display(12.0), ui::display_bold(12.0), FontId::new(14.0, FontFamily::Name("modern-bold".into())), FontId::new(14.0, FontFamily::Name("pixel".into())), FontId::new(14.0, FontFamily::Name("minecraft".into())), FontId::new(14.0, FontFamily::Name("minecraft-bold".into()))] {
                    let g = ctx.fonts(|fo| fo.layout_no_wrap("Äöü Spiel 0123 ß".into(), id, Color32::WHITE));
                    assert!(g.size().x > 10.0);
                }
            });
        }
    }
}
