//! Die neun Standard-Skins von Minecraft (entspricht src/launcher/defaultskins.js).
//! Die Texturen werden nicht mitgeliefert, sondern einmalig aus der Minecraft-Jar gelesen, die der Launcher
//! ohnehin heruntergeladen hat, und im Cache abgelegt.
use crate::skinstore::check_png;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const DEFAULTS: [(&str, &str, &str); 9] = [
    ("steve", "Steve", "classic"), ("alex", "Alex", "slim"), ("ari", "Ari", "classic"),
    ("efe", "Efe", "slim"), ("kai", "Kai", "classic"), ("makena", "Makena", "slim"),
    ("noor", "Noor", "slim"), ("sunny", "Sunny", "classic"), ("zuri", "Zuri", "classic"),
];

#[derive(Clone)]
pub struct DefaultSkin { pub key: String, pub name: String, pub model: String, pub png: Vec<u8> }

fn find_jars(game_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<(std::time::SystemTime, PathBuf)> = vec![];
    if let Ok(rd) = fs::read_dir(game_dir.join("versions")) {
        for e in rd.flatten() {
            let v = e.file_name().to_string_lossy().to_string();
            let jar = e.path().join(format!("{v}.jar"));
            if let Ok(m) = fs::metadata(&jar).and_then(|m| m.modified()) { out.push((m, jar)); }
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().map(|x| x.1).collect()
}

fn read_cache(dir: &Path) -> Vec<DefaultSkin> {
    DEFAULTS.iter().filter_map(|(key, name, model)| {
        let png = fs::read(dir.join(format!("{key}.png"))).ok()?;
        check_png(&png).ok()?;
        Some(DefaultSkin { key: key.to_string(), name: name.to_string(), model: model.to_string(), png })
    }).collect()
}

/// Textur in der Jar suchen: bevorzugt die passende Variante (wide/slim), sonst die andere,
/// sonst (ältere Versionen) der alte Pfad.
fn extract(zip: &mut zip::ZipArchive<fs::File>, key: &str, model: &str) -> Option<Vec<u8>> {
    let names: Vec<String> = zip.file_names().map(String::from).collect();
    let order = if model == "slim" { ["slim", "wide"] } else { ["wide", "slim"] };
    let mut cands: Vec<String> = vec![];
    for v in order { if let Some(n) = names.iter().find(|x| x.ends_with(&format!("textures/entity/player/{v}/{key}.png"))) { cands.push(n.clone()); } }
    if let Some(n) = names.iter().find(|x| x.ends_with(&format!("textures/entity/{key}.png"))) { cands.push(n.clone()); }
    let n = cands.first()?;
    let mut buf = vec![];
    zip.by_name(n).ok()?.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Standard-Skins aus dem Cache, sonst aus der Jar. Leere Liste, wenn noch keine Jar da ist.
pub fn load_defaults(cache_dir: &Path, game_dir: &Path) -> Vec<DefaultSkin> {
    let mut list = read_cache(cache_dir);
    if list.len() == DEFAULTS.len() { return list; }
    for jar in find_jars(game_dir) {
        let Ok(f) = fs::File::open(&jar) else { continue };
        let Ok(mut zip) = zip::ZipArchive::new(f) else { continue };
        let _ = fs::create_dir_all(cache_dir);
        let mut found = 0;
        for (key, _, model) in DEFAULTS {
            let Some(buf) = extract(&mut zip, key, model) else { continue };
            if check_png(&buf).is_err() { continue; }
            if fs::write(cache_dir.join(format!("{key}.png")), buf).is_ok() { found += 1; }
        }
        if found > 0 { list = read_cache(cache_dir); if !list.is_empty() { return list; } }
    }
    list
}
