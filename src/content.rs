//! Inhalte (Mods, Resource Packs, Shader), Welten und Logs einer Instanz (Port von mods.js, worlds.js, modinfo.js).
use anyhow::{bail, Result};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Mod, ResourcePack, Shader }

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Mod, Kind::ResourcePack, Kind::Shader];
    pub fn dir(self) -> &'static str {
        match self { Kind::Mod => "mods", Kind::ResourcePack => "resourcepacks", Kind::Shader => "shaderpacks" }
    }
    pub fn label(self) -> &'static str {
        match self { Kind::Mod => "Mod", Kind::ResourcePack => "Resource Pack", Kind::Shader => "Shader" }
    }
    fn ext(self) -> &'static str { if self == Kind::Mod { "jar" } else { "zip" } }
}

#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    pub file: String,
    pub enabled: bool,
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
    /// Bild-Schlüssel (URL oder "emb:…"), kommt nachgeladen
    pub icon: Option<String>,
    /// Besitzer laut Modrinth (Name, Avatar-URL)
    pub owner: Option<String>,
    pub owner_avatar: Option<String>,
    pub project_id: Option<String>,
}

impl Item {
    /// Stabiler Schlüssel (ohne ".disabled"), damit Infos beim An-/Ausschalten erhalten bleiben.
    pub fn key(&self) -> String { format!("{}/{}", self.kind.dir(), base_name(&self.file).to_lowercase()) }
}

const DISABLED: &str = ".disabled";

fn is_disabled(file: &str) -> bool { file.to_lowercase().ends_with(DISABLED) }

fn base_name(file: &str) -> &str {
    if is_disabled(file) { &file[..file.len() - DISABLED.len()] } else { file }
}

fn matches_kind(kind: Kind, file: &str) -> bool {
    base_name(file).to_lowercase().ends_with(&format!(".{}", kind.ext()))
}

fn pretty_name(file: &str) -> String {
    let b = base_name(file);
    let l = b.to_lowercase();
    let b = if l.ends_with(".jar") || l.ends_with(".zip") { &b[..b.len() - 4] } else { b };
    b.replace(['-', '_'], " ").trim().to_string()
}

fn read_zip_bytes(path: &Path, name: &str, max: u64) -> Option<Vec<u8>> {
    let f = fs::File::open(path).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    let mut e = z.by_name(name).ok()?;
    let mut b = Vec::new();
    Read::by_ref(&mut e).take(max).read_to_end(&mut b).ok()?;
    Some(b)
}

/// Name, Version, Autoren und Icon-Pfad aus der fabric.mod.json einer Mod.
fn mod_info(path: &Path, file: &str) -> (String, String, Vec<String>, Option<String>) {
    let mut name = pretty_name(file);
    let mut version = String::new();
    let mut authors: Vec<String> = vec![];
    let mut icon: Option<String> = None;
    if let Some(txt) = read_zip_bytes(path, "fabric.mod.json", 2 << 20) {
        let txt = String::from_utf8_lossy(&txt).into_owned();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(txt.trim_start_matches('\u{feff}')) {
            if let Some(n) = v.get("name").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) { name = n.to_string(); }
            else if let Some(n) = v.get("id").and_then(|x| x.as_str()) { name = n.to_string(); }
            if let Some(ver) = v.get("version").and_then(|x| x.as_str()) { version = ver.to_string(); }
            if let Some(arr) = v.get("authors").and_then(|x| x.as_array()) {
                authors = arr.iter().filter_map(|a| {
                    a.as_str().map(String::from).or_else(|| a.get("name").and_then(|n| n.as_str()).map(String::from))
                }).filter(|s| !s.is_empty()).collect();
            }
            icon = match v.get("icon") {
                Some(serde_json::Value::String(s)) => Some(s.clone()),
                Some(serde_json::Value::Object(o)) => o.iter()
                    .filter_map(|(k, val)| Some((k.parse::<u32>().ok()?, val.as_str()?.to_string())))
                    .max_by_key(|(k, _)| *k).map(|(_, p)| p),
                _ => None,
            };
        }
    }
    (name, version, authors, icon)
}

fn new_item(kind: Kind, file: String, name: String, version: String, authors: Vec<String>) -> Item {
    let enabled = !is_disabled(&file);
    Item { kind, file, enabled, name, version, authors, icon: None, owner: None, owner_avatar: None, project_id: None }
}

/// Wie `list_content`, liest aber keine Dateiinhalte (sofort fertig). Namen kommen aus dem Dateinamen;
/// die Details liefert `local_info` später.
pub fn list_content_quick(inst_dir: &Path) -> Vec<Item> {
    let mut out = vec![];
    for kind in Kind::ALL {
        let Ok(rd) = fs::read_dir(inst_dir.join(kind.dir())) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if !matches_kind(kind, &file) { continue; }
            if kind == Kind::Mod && file.to_lowercase().starts_with("fabric-api-") { continue; }
            if !e.path().is_file() { continue; }
            let name = pretty_name(&file);
            out.push(new_item(kind, file, name, String::new(), vec![]));
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub struct LocalInfo {
    pub key: String,
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
    /// eingebettetes Icon der Mod (Bytes einer Bilddatei)
    pub icon: Option<Vec<u8>>,
}

/// Liest Name, Version, Autoren und Icon aus den Mod-Dateien (langsam, im Hintergrund aufrufen).
pub fn local_info(inst_dir: &Path, items: &[Item]) -> Vec<LocalInfo> {
    items.iter().filter(|i| i.kind == Kind::Mod).map(|it| {
        let path = inst_dir.join(it.kind.dir()).join(&it.file);
        let (name, version, authors, icon_path) = mod_info(&path, &it.file);
        let icon = icon_path.and_then(|p| read_zip_bytes(&path, p.trim_start_matches('/'), 2 << 20));
        LocalInfo { key: it.key(), name, version, authors, icon }
    }).collect()
}

#[cfg(test)]
/// Alle zusätzlichen Inhalte einer Instanz (mit Datei-Details; die App nutzt `list_content_quick` + `local_info`). Die Fabric API verwaltet der Launcher selbst und blendet sie aus.
pub fn list_content(inst_dir: &Path) -> Vec<Item> {
    let mut out = vec![];
    for kind in Kind::ALL {
        let Ok(rd) = fs::read_dir(inst_dir.join(kind.dir())) else { continue };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            if !matches_kind(kind, &file) { continue; }
            if kind == Kind::Mod && file.to_lowercase().starts_with("fabric-api-") { continue; }
            let path = e.path();
            if !path.is_file() { continue; }
            let (name, version, authors) = if kind == Kind::Mod {
                let (n, v, a, _) = mod_info(&path, &file);
                (n, v, a)
            } else {
                (pretty_name(&file), String::new(), vec![])
            };
            out.push(new_item(kind, file, name, version, authors));
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

fn safe_name(kind: Kind, file: &str) -> Result<String> {
    let ok = Path::new(file).file_name().map(|n| n.to_string_lossy() == file).unwrap_or(false);
    if !ok || !matches_kind(kind, file) { bail!("Ungültiger Dateiname."); }
    Ok(file.to_string())
}

/// Aktivieren/Deaktivieren = Endung <-> Endung.disabled (Minecraft ignoriert .disabled-Dateien).
pub fn toggle_content(inst_dir: &Path, kind: Kind, file: &str) -> Result<String> {
    let name = safe_name(kind, file)?;
    let dir = inst_dir.join(kind.dir());
    let next = if is_disabled(&name) { base_name(&name).to_string() } else { format!("{name}{DISABLED}") };
    if dir.join(&next).exists() { bail!("Es gibt schon eine Datei mit diesem Namen."); }
    fs::rename(dir.join(&name), dir.join(&next))?;
    Ok(next)
}

pub fn delete_content(inst_dir: &Path, kind: Kind, file: &str) -> Result<()> {
    let name = safe_name(kind, file)?;
    let p = inst_dir.join(kind.dir()).join(name);
    if p.exists() { fs::remove_file(p)?; }
    Ok(())
}

/// Enthält ein Zip "shaders/" (und kein "assets/"), ist es ein Shader, sonst ein Resource Pack.
fn zip_kind(path: &Path) -> Kind {
    let Ok(f) = fs::File::open(path) else { return Kind::ResourcePack };
    let Ok(z) = zip::ZipArchive::new(f) else { return Kind::ResourcePack };
    let shaders = z.file_names().any(|n| n.starts_with("shaders/"));
    let assets = z.file_names().any(|n| n.starts_with("assets/"));
    if shaders && !assets { Kind::Shader } else { Kind::ResourcePack }
}

/// .jar -> mods, .zip -> resourcepacks oder shaderpacks. Gibt die Anzahl der kopierten Dateien zurück.
pub fn add_content(inst_dir: &Path, sources: &[PathBuf]) -> Result<usize> {
    let mut count = 0;
    for src in sources {
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
        let l = name.to_lowercase();
        let kind = if l.ends_with(".jar") { Kind::Mod } else if l.ends_with(".zip") { zip_kind(src) } else { continue };
        let dir = inst_dir.join(kind.dir());
        fs::create_dir_all(&dir)?;
        fs::copy(src, dir.join(&name))?;
        count += 1;
    }
    Ok(count)
}

// ---------- Welten ----------

#[allow(dead_code)]
enum Nbt { Byte(i8), Short(i16), Int(i32), Long(i64), Str(String), List(Vec<Nbt>), Compound(Vec<(String, Nbt)>), Other }

struct Rd<'a> { b: &'a [u8], p: usize }

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let e = self.p.checked_add(n)?;
        let s = self.b.get(self.p..e)?;
        self.p = e;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> { Some(self.take(1)?[0]) }
    fn i16(&mut self) -> Option<i16> { Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?)) }
    fn i32(&mut self) -> Option<i32> { Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?)) }
    fn i64(&mut self) -> Option<i64> { Some(i64::from_be_bytes(self.take(8)?.try_into().ok()?)) }
    fn str(&mut self) -> Option<String> {
        let n = self.i16()? as u16 as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn val(&mut self, t: u8, depth: u32) -> Option<Nbt> {
        if depth > 32 { return None; }
        Some(match t {
            1 => Nbt::Byte(self.u8()? as i8),
            2 => Nbt::Short(self.i16()?),
            3 => Nbt::Int(self.i32()?),
            4 => Nbt::Long(self.i64()?),
            5 => { self.take(4)?; Nbt::Other }
            6 => { self.take(8)?; Nbt::Other }
            7 => { let n = self.i32()?; if n < 0 { return None; } self.take(n as usize)?; Nbt::Other }
            8 => Nbt::Str(self.str()?),
            9 => {
                let et = self.u8()?;
                let n = self.i32()?;
                if n < 0 { return None; }
                let mut v = vec![];
                for _ in 0..n { v.push(self.val(et, depth + 1)?); }
                Nbt::List(v)
            }
            10 => {
                let mut v = vec![];
                loop {
                    let t = self.u8()?;
                    if t == 0 { break; }
                    let k = self.str()?;
                    v.push((k, self.val(t, depth + 1)?));
                }
                Nbt::Compound(v)
            }
            11 => { let n = self.i32()?; if n < 0 { return None; } self.take((n as usize).checked_mul(4)?)?; Nbt::Other }
            12 => { let n = self.i32()?; if n < 0 { return None; } self.take((n as usize).checked_mul(8)?)?; Nbt::Other }
            _ => return None,
        })
    }
}

fn get<'a>(n: &'a Nbt, key: &str) -> Option<&'a Nbt> {
    match n { Nbt::Compound(v) => v.iter().find(|(k, _)| k == key).map(|(_, x)| x), _ => None }
}
fn as_int(n: &Nbt) -> Option<i64> {
    match n { Nbt::Byte(x) => Some(*x as i64), Nbt::Short(x) => Some(*x as i64), Nbt::Int(x) => Some(*x as i64), Nbt::Long(x) => Some(*x), _ => None }
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub folder: String,
    pub name: String,
    /// survival | creative | adventure | spectator | ""
    pub mode: String,
    pub hardcore: bool,
    pub version: String,
    pub last_played: u64,
    /// Änderungszeit von icon.png in ms (0 = kein Weltbild)
    pub icon_stamp: u64,
}

fn read_level(dir: &Path) -> Option<World> {
    let raw = fs::read(dir.join("level.dat")).ok()?;
    if raw.len() > 20 << 20 { return None; }
    let mut buf = vec![];
    flate2::read::GzDecoder::new(&raw[..]).take(64 << 20).read_to_end(&mut buf).ok()?;
    let mut r = Rd { b: &buf, p: 0 };
    if r.u8()? != 10 { return None; }
    r.str()?;
    let root = r.val(10, 0)?;
    let d = get(&root, "Data")?;
    let mut w = World::default();
    if let Some(Nbt::Str(s)) = get(d, "LevelName") { w.name = s.clone(); }
    if let Some(g) = get(d, "GameType").and_then(as_int) {
        w.mode = match g { 0 => "survival", 1 => "creative", 2 => "adventure", 3 => "spectator", _ => "" }.into();
    }
    w.hardcore = get(d, "hardcore").and_then(as_int).unwrap_or(0) != 0;
    w.last_played = get(d, "LastPlayed").and_then(as_int).unwrap_or(0).max(0) as u64;
    if let Some(Nbt::Str(s)) = get(d, "Version").and_then(|v| get(v, "Name")) { w.version = s.clone(); }
    Some(w)
}

pub fn list_worlds(saves: &Path) -> Vec<World> {
    let mut out = vec![];
    let Ok(rd) = fs::read_dir(saves) else { return out };
    for e in rd.flatten() {
        let folder = e.file_name().to_string_lossy().to_string();
        let path = e.path();
        if folder.starts_with('.') || !path.is_dir() || !path.join("level.dat").exists() { continue; }
        let mut w = read_level(&path).unwrap_or_default();
        if w.name.is_empty() { w.name = folder.clone(); }
        if w.last_played == 0 {
            w.last_played = fs::metadata(&path).and_then(|m| m.modified()).ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
        }
        w.icon_stamp = fs::metadata(path.join("icon.png")).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| (d.as_millis() as u64).max(1)).unwrap_or(0);
        w.folder = folder;
        out.push(w);
    }
    out.sort_by_key(|w| std::cmp::Reverse(w.last_played));
    out
}

pub fn world_path(saves: &Path, folder: &str) -> Result<PathBuf> {
    let ok = Path::new(folder).file_name().map(|n| n.to_string_lossy() == folder).unwrap_or(false);
    if !ok || folder.starts_with('.') { bail!("Ungültiger Weltname."); }
    let full = saves.join(folder);
    if !full.join("level.dat").exists() { bail!("Diese Welt gibt es nicht (mehr)."); }
    Ok(full)
}

pub fn delete_world(saves: &Path, folder: &str) -> Result<()> {
    fs::remove_dir_all(world_path(saves, folder)?)?;
    Ok(())
}

/// Weltsymbol (icon.png im Weltordner), höchstens 1 MB
pub fn world_icon(saves: &Path, folder: &str) -> Option<Vec<u8>> {
    let p = world_path(saves, folder).ok()?.join("icon.png");
    if fs::metadata(&p).ok()?.len() > 1 << 20 { return None; }
    fs::read(p).ok()
}

// ---------- Server (servers.dat), „zuletzt gespielt“ und Status-Ping (Port von serverlist.js) ----------

#[derive(Clone, Debug)]
pub struct Server { pub name: String, pub ip: String, pub icon: Option<Vec<u8>> }

/// Adresse wie `host` oder `host:port` (wie im Original: Buchstaben, Ziffern, `.-_`, Port 1–65535)
pub fn valid_address(ip: &str) -> bool {
    let (host, port) = match ip.rsplit_once(':') { Some((h, p)) => (h, Some(p)), None => (ip, None) };
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) { return false; }
    match port {
        None => true,
        Some(p) => !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u32>().map(|n| (1..=65535).contains(&n)).unwrap_or(false),
    }
}

/// Server der Instanz aus servers.dat (unkomprimiertes NBT)
pub fn read_servers(inst_dir: &Path) -> Vec<Server> {
    use base64::Engine;
    let inner = || -> Option<Vec<Server>> {
        let buf = fs::read(inst_dir.join("servers.dat")).ok()?;
        if buf.len() > 5 << 20 { return None; }
        let mut r = Rd { b: &buf, p: 0 };
        if r.u8()? != 10 { return None; }
        r.str()?;
        let root = r.val(10, 0)?;
        let Some(Nbt::List(list)) = get(&root, "servers") else { return None };
        let mut out = vec![];
        for s in list {
            let ip = match get(s, "ip") { Some(Nbt::Str(x)) => x.clone(), _ => continue };
            if !valid_address(&ip) { continue; }
            let name: String = match get(s, "name") { Some(Nbt::Str(x)) if !x.is_empty() => x.chars().take(60).collect(), _ => ip.clone() };
            let icon = match get(s, "icon") {
                Some(Nbt::Str(b)) if b.len() < 400_000 => base64::engine::general_purpose::STANDARD.decode(b).ok(),
                _ => None,
            };
            out.push(Server { name, ip, icon });
        }
        Some(out)
    };
    inner().unwrap_or_default()
}

const RECENT_FILE: &str = "crafter-recent.json";

/// Wann ein Server über den Launcher gestartet wurde (servers.dat enthält keine Zeitangaben), ip -> ms seit 1970
pub fn read_recent(inst_dir: &Path) -> std::collections::HashMap<String, u64> {
    let v: Option<serde_json::Value> = fs::read(inst_dir.join(RECENT_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    v.and_then(|v| v["servers"].as_object().map(|o| {
        o.iter().filter_map(|(k, t)| t.as_u64().or_else(|| t.as_f64().map(|f| f.max(0.0) as u64)).map(|t| (k.clone(), t))).collect()
    })).unwrap_or_default()
}

pub fn mark_server(inst_dir: &Path, ip: &str) {
    let mut servers = read_recent(inst_dir);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    servers.insert(ip.to_string(), now);
    let _ = fs::create_dir_all(inst_dir);
    if let Ok(b) = serde_json::to_vec_pretty(&serde_json::json!({ "servers": servers })) { let _ = fs::write(inst_dir.join(RECENT_FILE), b); }
}

fn put_varint(out: &mut Vec<u8>, mut n: u32) {
    loop {
        let mut b = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 { b |= 0x80; }
        out.push(b);
        if n == 0 { break; }
    }
}
fn get_varint(b: &[u8], pos: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for i in 0..5 {
        let x = *b.get(*pos)?;
        *pos += 1;
        v |= ((x & 0x7f) as u32) << (7 * i);
        if x & 0x80 == 0 { return Some(v); }
    }
    None
}
fn packet(id: u32, body: &[u8]) -> Vec<u8> {
    let mut d = vec![];
    put_varint(&mut d, id);
    d.extend_from_slice(body);
    let mut p = vec![];
    put_varint(&mut p, d.len() as u32);
    p.extend(d);
    p
}

/// Status eines Servers (Minecraft Server List Ping): `Some((Spieler, Plätze))` oder `None`, wenn er nicht antwortet.
/// (SRV-Einträge werden nicht aufgelöst: `host` ohne Port nutzt 25565.)
pub fn ping(address: &str) -> Option<(u32, u32)> {
    use std::io::Write;
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    if !valid_address(address) { return None; }
    let (host, port) = match address.rsplit_once(':') { Some((h, p)) => (h, p.parse::<u16>().ok()?), None => (address, 25565u16) };
    let addr = (host, port).to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(3000)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(3000))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(3000))).ok()?;
    let mut hs = vec![];
    put_varint(&mut hs, 765);
    put_varint(&mut hs, host.len() as u32);
    hs.extend_from_slice(host.as_bytes());
    hs.extend_from_slice(&port.to_be_bytes());
    put_varint(&mut hs, 1);
    let mut out = packet(0, &hs);
    out.extend(packet(0, &[]));
    s.write_all(&out).ok()?;
    // Länge der Antwort (VarInt), danach das Paket
    let mut len = 0u32;
    for i in 0..5 {
        let mut b = [0u8; 1];
        s.read_exact(&mut b).ok()?;
        len |= ((b[0] & 0x7f) as u32) << (7 * i);
        if b[0] & 0x80 == 0 { break; }
        if i == 4 { return None; }
    }
    if len == 0 || len > 1 << 20 { return None; }
    let mut body = vec![0u8; len as usize];
    s.read_exact(&mut body).ok()?;
    let mut pos = 0;
    if get_varint(&body, &mut pos)? != 0 { return None; }
    let sl = get_varint(&body, &mut pos)? as usize;
    let json = body.get(pos..pos.checked_add(sl)?)?;
    let v: serde_json::Value = serde_json::from_slice(json).ok()?;
    Some((v["players"]["online"].as_u64().unwrap_or(0) as u32, v["players"]["max"].as_u64().unwrap_or(0) as u32))
}

/// Die letzten 300 Zeilen des Logs vom letzten Start.
pub fn read_log(inst_dir: &Path) -> String {
    let Ok(bytes) = fs::read(inst_dir.join("logs").join("launcher-game.log")) else { return String::new() };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(300);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn s(out: &mut Vec<u8>, t: &str) { out.extend((t.len() as u16).to_be_bytes()); out.extend(t.as_bytes()); }

    #[test]
    fn welten_und_inhalte() {
        let tmp = std::env::temp_dir().join(format!("crafter-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let w = tmp.join("saves").join("Welt1");
        fs::create_dir_all(&w).unwrap();

        let mut nbt = vec![10u8]; s(&mut nbt, "");
        nbt.push(10); s(&mut nbt, "Data");
        nbt.push(8); s(&mut nbt, "LevelName"); s(&mut nbt, "Meine Welt");
        nbt.push(3); s(&mut nbt, "GameType"); nbt.extend(1i32.to_be_bytes());
        nbt.push(1); s(&mut nbt, "hardcore"); nbt.push(0);
        nbt.push(4); s(&mut nbt, "LastPlayed"); nbt.extend(1_700_000_000_000i64.to_be_bytes());
        nbt.push(10); s(&mut nbt, "Version"); nbt.push(8); s(&mut nbt, "Name"); s(&mut nbt, "1.21.1"); nbt.push(0);
        nbt.push(0); nbt.push(0);
        let mut enc = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        enc.write_all(&nbt).unwrap();
        fs::write(w.join("level.dat"), enc.finish().unwrap()).unwrap();

        let ws = list_worlds(&tmp.join("saves"));
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].name, "Meine Welt");
        assert_eq!(ws[0].mode, "creative");
        assert_eq!(ws[0].version, "1.21.1");
        assert!(!ws[0].hardcore);
        assert_eq!(ws[0].last_played, 1_700_000_000_000);

        fs::create_dir_all(tmp.join("mods")).unwrap();
        fs::write(tmp.join("mods/sodium-fabric-1.0.jar"), b"x").unwrap();
        fs::write(tmp.join("mods/fabric-api-0.1.jar"), b"x").unwrap();
        let items = list_content(&tmp);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "sodium fabric 1.0");
        assert!(items[0].enabled);
        toggle_content(&tmp, Kind::Mod, "sodium-fabric-1.0.jar").unwrap();
        assert!(!list_content(&tmp)[0].enabled);
        toggle_content(&tmp, Kind::Mod, "sodium-fabric-1.0.jar.disabled").unwrap();
        assert!(list_content(&tmp)[0].enabled);
        assert!(toggle_content(&tmp, Kind::Mod, "../x.jar").is_err());
        delete_content(&tmp, Kind::Mod, "sodium-fabric-1.0.jar").unwrap();
        assert!(list_content(&tmp).is_empty());

        delete_world(&tmp.join("saves"), "Welt1").unwrap();
        assert!(list_worlds(&tmp.join("saves")).is_empty());
        assert!(delete_world(&tmp.join("saves"), "..").is_err());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn serveradressen_und_varint() {
        assert!(valid_address("play.example.com") && valid_address("localhost:25566") && valid_address("my_host-1.net"));
        assert!(!valid_address("") && !valid_address("a b") && !valid_address("host:0") && !valid_address("host:70000") && !valid_address("host:") && !valid_address("a:b:25565"));
        let mut v = vec![];
        put_varint(&mut v, 300);
        let mut pos = 0;
        assert_eq!(get_varint(&v, &mut pos), Some(300));
        assert_eq!(pos, v.len());
    }

    #[test]
    fn zuletzt_gespielte_server_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cl-recent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(read_recent(&dir).is_empty());
        mark_server(&dir, "mc.example.com");
        mark_server(&dir, "localhost:25566");
        let r = read_recent(&dir);
        assert_eq!(r.len(), 2);
        assert!(r["mc.example.com"] > 0);
        assert!(read_servers(&dir).is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
