#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]

mod accounts;
mod authlib;
mod capes;
mod defaultskins;
mod discord;
mod mcfont;
mod mcservices;
mod mctag;
mod app;
mod config;
mod content;
mod modcache;
mod modhub;
mod mdview;
mod cosmetics;
mod fabric;
mod fx;
mod instances;
mod java;
mod launch;
mod modrinth;
mod mosaicary;
mod mojang;
mod msauth;
mod news;
mod paths;
mod profile;
mod settings;
mod skin3d;
mod skinmesh;
mod skinsearch;
mod skinserver;
mod skinstore;
mod theme;
mod tokens;
mod ui;
mod updater;
mod util;
mod weblogin;
mod wingmodel;
mod wings;

fn icon() -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/app-icon.png")).ok()?.to_rgba8();
    Some(eframe::egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

fn main() -> eframe::Result<()> {
    // Anmelde-Fenster: derselbe Launcher, nur mit der Microsoft-Seite im Fenster
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--ms-login") {
        // optional: x y Breite Höhe des Launchers, um das Fenster mittig darüber zu öffnen
        let nums: Vec<i32> = args.iter().skip(3).take(4).filter_map(|a| a.parse().ok()).collect();
        let center = if nums.len() == 4 { Some([nums[0], nums[1], nums[2], nums[3]]) } else { None };
        match args.get(2) { Some(url) => weblogin::run(url, center), None => std::process::exit(weblogin::UNAVAILABLE) }
    }
    let mut vp = eframe::egui::ViewportBuilder::default()
        .with_inner_size([1280.0, 760.0])
        .with_min_inner_size([900.0, 600.0])
        .with_decorations(false)
        .with_title("CrafterClient Launcher");
    if let Some(i) = icon() { vp = vp.with_icon(i); }
    // Erst mit Kantenglättung (sauberere 3D-Figur); gibt es sie auf diesem PC nicht, ohne starten
    let run = |ms: u16| eframe::run_native("CrafterClient",
        eframe::NativeOptions { viewport: vp.clone(), multisampling: ms, ..Default::default() },
        Box::new(|cc| Box::new(app::App::new(cc))));
    match run(4) {
        Ok(()) => Ok(()),
        Err(e) => { eprintln!("Start mit Kantenglättung nicht möglich ({e}), starte ohne."); run(0) }
    }
}
