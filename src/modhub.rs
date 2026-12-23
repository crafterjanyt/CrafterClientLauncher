//! Modrinth: Suche, Projekt-Erkennung über SHA-1, Installation (Port aus modrinth.js).
use crate::util::{download, fetch_json, post_json, sha1_file, DlOpts};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const BASE: &str = "https://api.modrinth.com/v2";
const FABRIC_API_ID: &str = "P7dR8mSH";
pub const PAGE: u64 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PType { Mod, ResourcePack, DataPack, Shader }

impl PType {
    pub const ALL: [PType; 4] = [PType::Mod, PType::ResourcePack, PType::DataPack, PType::Shader];
    fn facet(self) -> &'static str {
        match self {
            PType::Mod => "project_type:mod",
            PType::ResourcePack => "project_type:resourcepack",
            PType::DataPack => "all_project_types:datapack",
            PType::Shader => "project_type:shader",
        }
    }
    fn category(self) -> Option<&'static str> {
        match self { PType::Mod => Some("fabric"), PType::Shader => Some("iris"), _ => None }
    }
    fn loaders(self) -> &'static [&'static str] {
        match self { PType::Mod => &["fabric"], PType::ResourcePack => &["minecraft"], PType::DataPack => &["datapack"], PType::Shader => &["iris"] }
    }
    fn ext(self) -> &'static str { if self == PType::Mod { ".jar" } else { ".zip" } }
    pub fn tab(self) -> &'static str {
        match self { PType::Mod => "MODS", PType::ResourcePack => "RESOURCE PACKS", PType::DataPack => "DATA PACKS", PType::Shader => "SHADERS" }
    }
    pub fn title(self) -> &'static str {
        match self {
            PType::Mod => "MODS AUF MODRINTH", PType::ResourcePack => "RESOURCE PACKS AUF MODRINTH",
            PType::DataPack => "DATA PACKS AUF MODRINTH", PType::Shader => "SHADER AUF MODRINTH",
        }
    }
    pub fn placeholder(self) -> &'static str {
        match self {
            PType::Mod => "Mods suchen …", PType::ResourcePack => "Resource Packs suchen …",
            PType::DataPack => "Data Packs suchen …", PType::Shader => "Shader suchen …",
        }
    }
    pub fn none(self) -> &'static str {
        match self {
            PType::Mod => "Keine Mods gefunden.", PType::ResourcePack => "Keine Resource Packs gefunden.",
            PType::DataPack => "Keine Data Packs gefunden.", PType::Shader => "Keine Shader gefunden.",
        }
    }
    pub fn badge(self, mc: &str) -> String {
        match self { PType::Mod => format!("FABRIC · MINECRAFT {mc}"), PType::Shader => format!("IRIS · MINECRAFT {mc}"), _ => format!("MINECRAFT {mc}") }
    }
    pub fn done_note(self) -> Option<&'static str> {
        match self {
            PType::ResourcePack => Some("Installiert. Im Spiel unter Optionen → Ressourcenpakete aktivieren."),
            PType::Shader => Some("Installiert. Zum Verwenden wird die Mod „Iris Shaders“ benötigt."),
            _ => None,
        }
    }
}

pub const SORTS: [(&str, &str); 5] = [
    ("relevance", "Relevanz"), ("downloads", "Meiste Downloads"), ("follows", "Beliebtheit"),
    ("newest", "Neueste"), ("updated", "Zuletzt aktualisiert"),
];

#[derive(Clone, Debug)]
pub struct Hit {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub downloads: u64,
    pub follows: u64,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub client_side: String,
    pub server_side: String,
    pub updated: u64,
}

pub struct SearchRes { pub total: u64, pub hits: Vec<Hit> }

/// RFC-3339 ("2026-12-17T10:20:30.1Z") -> Millisekunden seit 1970.
pub fn parse_ts(s: &str) -> u64 {
    let n = |a: usize, l: usize| s.get(a..a + l).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d), Some(h), Some(mi), Some(se)) = (n(0, 4), n(5, 2), n(8, 2), n(11, 2), n(14, 2), n(17, 2)) else { return 0 };
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + se;
    (secs.max(0) as u64) * 1000
}

fn url_with(path: &str, params: &[(&str, String)]) -> Result<String> {
    Ok(reqwest::Url::parse_with_params(&format!("{BASE}{path}"), params)?.to_string())
}

fn str_of(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }

pub fn search(query: &str, mc: &str, sort: &str, offset: u64, ty: PType) -> Result<SearchRes> {
    let mut facets = vec![json!([ty.facet()]), json!([format!("versions:{mc}")])];
    if let Some(c) = ty.category() { facets.push(json!([format!("categories:{c}")])); }
    let sort = if SORTS.iter().any(|(k, _)| *k == sort) { sort } else { "relevance" };
    let url = url_with("/search", &[
        ("query", query.chars().take(100).collect::<String>()),
        ("facets", Value::Array(facets).to_string()),
        ("index", sort.to_string()),
        ("limit", PAGE.to_string()),
        ("offset", offset.to_string()),
    ])?;
    let r = fetch_json(&url)?;
    let hits = r["hits"].as_array().cloned().unwrap_or_default().iter().map(|h| Hit {
        id: str_of(h, "project_id"),
        slug: str_of(h, "slug"),
        title: str_of(h, "title"),
        author: str_of(h, "author"),
        description: str_of(h, "description"),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        follows: h["follows"].as_u64().unwrap_or(0),
        icon: h["icon_url"].as_str().filter(|s| !s.is_empty()).map(String::from),
        categories: h["categories"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default(),
        client_side: str_of(h, "client_side"),
        server_side: str_of(h, "server_side"),
        updated: parse_ts(h["date_modified"].as_str().unwrap_or("")),
    }).collect();
    Ok(SearchRes { total: r["total_hits"].as_u64().unwrap_or(0), hits })
}

// ---------- Projekte erkennen (SHA-1) ----------

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub project_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub owner: Option<String>,
    pub owner_avatar: Option<String>,
}

static HASHES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static METAS: Mutex<Option<HashMap<String, Option<Meta>>>> = Mutex::new(None);

/// SHA-1 einer Datei, gemerkt nach Pfad + Änderungszeit + Größe.
pub fn cached_sha1(path: &Path) -> Option<String> {
    let st = std::fs::metadata(path).ok()?;
    if !st.is_file() || st.len() > 300 * 1024 * 1024 { return None; }
    let mtime = st.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    let key = format!("{}|{}|{}", path.display(), mtime, st.len());
    if let Some(h) = HASHES.lock().ok()?.as_ref().and_then(|m| m.get(&key)) { return Some(h.clone()); }
    let h = sha1_file(path).ok()?;
    HASHES.lock().ok()?.get_or_insert_with(HashMap::new).insert(key, h.clone());
    Some(h)
}

fn chunks<T: Clone>(v: &[T], n: usize) -> Vec<Vec<T>> { v.chunks(n).map(|c| c.to_vec()).collect() }

fn ids_url(kind: &str, ids: &[String]) -> Result<String> { url_with(&format!("/{kind}"), &[("ids", json!(ids).to_string())]) }

type Owner = (String, Option<String>);

/// Organisation eines Projekts über die v3-API. Some(None) = sicher keine Organisation, None = unbekannt (Netzfehler).
static ORG_OF: Mutex<Option<HashMap<String, Option<Owner>>>> = Mutex::new(None);

fn org_of(pid: &str) -> Option<Option<Owner>> {
    if let Some(r) = ORG_OF.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(pid).cloned())) { return Some(r); }
    let res: Option<Option<Owner>> = match fetch_json(&format!("https://api.modrinth.com/v3/project/{pid}/organization")) {
        Ok(v) => Some(v["name"].as_str().filter(|s| !s.is_empty()).map(|n| (n.to_string(), v["icon_url"].as_str().map(String::from)))),
        Err(e) => match e.downcast_ref::<crate::util::HttpStatus>() { Some(h) if h.0 == 404 => Some(None), _ => None },
    };
    if let Some(r) = &res { if let Ok(mut g) = ORG_OF.lock() { g.get_or_insert_with(HashMap::new).insert(pid.to_string(), r.clone()); } }
    res
}

/// Besitzer je Projekt: Organisation (z. B. CaffeineMC bei Sodium), sonst der Owner des Teams. Best-Effort.
/// Die Organisation wird auf drei Wegen gesucht: 1. ID im Projekt, 2. Einzelabfrage (v3), 3. Team-Owner.
fn owners_for(projects: &[Value]) -> HashMap<String, Owner> {
    let mut out: HashMap<String, Owner> = HashMap::new();
    // 1. Organisation steht im Projekt
    let mut orgs: HashMap<String, Owner> = HashMap::new();
    let org_ids: Vec<String> = projects.iter().filter_map(|p| p["organization"].as_str().map(String::from)).collect::<HashSet<_>>().into_iter().collect();
    for part in chunks(&org_ids, 50) {
        if let Ok(url) = ids_url("organizations", &part) {
            if let Ok(Value::Array(list)) = fetch_json(&url) {
                for o in list { orgs.insert(str_of(&o, "id"), (str_of(&o, "name"), o["icon_url"].as_str().map(String::from))); }
            }
        }
    }
    for p in projects {
        if let Some(o) = p["organization"].as_str().and_then(|oid| orgs.get(oid)) { out.insert(str_of(p, "id"), o.clone()); }
    }
    // 2. Einzelabfrage für alle übrigen (je 6 gleichzeitig)
    let rest: Vec<String> = projects.iter().map(|p| str_of(p, "id")).filter(|id| !id.is_empty() && !out.contains_key(id)).collect();
    if !rest.is_empty() {
        let found: Mutex<HashMap<String, Owner>> = Mutex::new(HashMap::new());
        std::thread::scope(|sc| {
            for part in rest.chunks(rest.len().div_ceil(6).max(1)) {
                let found = &found;
                sc.spawn(move || {
                    for pid in part {
                        if let Some(Some(o)) = org_of(pid) { if let Ok(mut g) = found.lock() { g.insert(pid.clone(), o); } }
                    }
                });
            }
        });
        if let Ok(g) = found.into_inner() { out.extend(g); }
    }
    // 3. Team-Owner für den Rest
    let need_team: Vec<&Value> = projects.iter().filter(|p| !out.contains_key(&str_of(p, "id")) && p["team"].as_str().is_some()).collect();
    let team_ids: Vec<String> = need_team.iter().filter_map(|p| p["team"].as_str().map(String::from)).collect::<HashSet<_>>().into_iter().collect();
    let mut teams: HashMap<String, Owner> = HashMap::new();
    for part in chunks(&team_ids, 50) {
        if let Ok(url) = ids_url("teams", &part) {
            if let Ok(Value::Array(list)) = fetch_json(&url) {
                for members in list {
                    let Some(arr) = members.as_array() else { continue };
                    let Some(m) = arr.iter().find(|x| x["role"] == "Owner").or(arr.first()) else { continue };
                    teams.insert(str_of(m, "team_id"), (str_of(&m["user"], "username"), m["user"]["avatar_url"].as_str().map(String::from)));
                }
            }
        }
    }
    for p in need_team {
        if let Some(t) = p["team"].as_str().and_then(|t| teams.get(t)) { out.insert(str_of(p, "id"), t.clone()); }
    }
    out
}

/// Besitzer (Organisation oder Autor) für Projekt-IDs, z. B. für Suchtreffer.
pub fn owners_for_ids(ids: &[String]) -> HashMap<String, (String, Option<String>)> {
    let mut projects: Vec<Value> = vec![];
    for part in chunks(ids, 50) {
        if let Ok(Value::Array(l)) = ids_url("projects", &part).and_then(|u| fetch_json(&u)) { projects.extend(l); }
    }
    owners_for(&projects)
}

/// hash -> Projektinfos (Titel, Icon, Besitzer). Unbekannte Dateien fehlen im Ergebnis.
pub fn lookup_meta(hashes: &[String]) -> Result<HashMap<String, Meta>> {
    let mut unknown: Vec<String> = {
        let g = METAS.lock().map_err(|_| anyhow!("Cache"))?;
        let m = g.as_ref();
        hashes.iter().filter(|h| m.map_or(true, |m| !m.contains_key(*h))).cloned().collect::<HashSet<_>>().into_iter().collect()
    };
    unknown.sort();
    if !unknown.is_empty() {
        let found = post_json(&format!("{BASE}/version_files"), &json!({ "hashes": unknown, "algorithm": "sha1" }))?;
        let found = found.as_object().cloned().unwrap_or_default();
        let proj_ids: Vec<String> = found.values().filter_map(|v| v["project_id"].as_str().map(String::from)).collect::<HashSet<_>>().into_iter().collect();
        let mut projects: Vec<Value> = vec![];
        let mut failed = 0;
        for part in chunks(&proj_ids, 50) {
            match ids_url("projects", &part).and_then(|u| fetch_json(&u)) {
                Ok(Value::Array(l)) => projects.extend(l),
                _ => failed += 1,
            }
        }
        if !proj_ids.is_empty() && failed == chunks(&proj_ids, 50).len() { bail!("Modrinth ist gerade nicht erreichbar."); }
        let owners = owners_for(&projects);
        let by_id: HashMap<String, &Value> = projects.iter().map(|p| (str_of(p, "id"), p)).collect();
        let mut g = METAS.lock().map_err(|_| anyhow!("Cache"))?;
        let m = g.get_or_insert_with(HashMap::new);
        for h in &unknown {
            match found.get(h) {
                None => { m.insert(h.clone(), None); }
                Some(v) => {
                    let pid = str_of(v, "project_id");
                    if let Some(p) = by_id.get(&pid) {
                        let o = owners.get(&pid);
                        m.insert(h.clone(), Some(Meta {
                            project_id: pid, title: str_of(p, "title"),
                            icon: p["icon_url"].as_str().filter(|s| !s.is_empty()).map(String::from),
                            owner: o.map(|x| x.0.clone()), owner_avatar: o.and_then(|x| x.1.clone()),
                        }));
                    }
                }
            }
        }
    }
    let g = METAS.lock().map_err(|_| anyhow!("Cache"))?;
    let mut out = HashMap::new();
    if let Some(m) = g.as_ref() {
        for h in hashes { if let Some(Some(meta)) = m.get(h) { out.insert(h.clone(), meta.clone()); } }
    }
    Ok(out)
}

// ---------- Installieren ----------

fn valid_id(s: &str) -> bool { s.len() == 8 && s.chars().all(|c| c.is_ascii_alphanumeric()) }

fn versions_of(project: &str, mc: &str, loaders: Option<&[&str]>) -> Result<Vec<Value>> {
    let mut p = vec![("game_versions", json!([mc]).to_string())];
    if let Some(l) = loaders { p.push(("loaders", json!(l).to_string())); }
    let url = url_with(&format!("/project/{project}/version"), &p)?;
    Ok(fetch_json(&url)?.as_array().cloned().unwrap_or_default())
}

fn best_version(project: &str, mc: &str, ty: PType) -> Result<Value> {
    let mut list = versions_of(project, mc, Some(ty.loaders()))?;
    if list.is_empty() && ty != PType::Mod { list = versions_of(project, mc, None)?; }
    if list.is_empty() { bail!("Keine passende Version für Minecraft {mc} gefunden."); }
    let pick = list.iter().find(|v| v["version_type"] == "release").or_else(|| list.iter().find(|v| v["version_type"] == "beta")).unwrap_or(&list[0]);
    Ok(pick.clone())
}

struct Planned { name: String, url: String, sha1: Option<String>, size: Option<u64> }

fn plan_file(ver: &Value, ext: &str) -> Result<Planned> {
    let files = ver["files"].as_array().cloned().unwrap_or_default();
    let f = files.iter().find(|f| f["primary"] == true).or(files.first()).ok_or_else(|| anyhow!("Die Version enthält keine Datei."))?;
    let raw = str_of(f, "filename");
    let name = Path::new(&raw).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if name.is_empty() || !name.to_lowercase().ends_with(ext) { bail!("Die Datei ist keine {ext}-Datei."); }
    Ok(Planned { name, url: str_of(f, "url"), sha1: f["hashes"]["sha1"].as_str().map(String::from), size: f["size"].as_u64() })
}

fn fetch_to(dir: &Path, p: &Planned) -> Result<()> {
    let opts = DlOpts { sha1: p.sha1.as_deref(), size: p.size };
    download(&p.url, &dir.join(&p.name), &opts, None)?;
    Ok(())
}

fn installed_projects(mods_dir: &Path) -> HashSet<String> {
    let mut hashes = vec![];
    if let Ok(rd) = std::fs::read_dir(mods_dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.ends_with(".jar") || n.ends_with(".jar.disabled") { if let Some(h) = cached_sha1(&e.path()) { hashes.push(h); } }
        }
    }
    lookup_meta(&hashes).map(|m| m.into_values().map(|x| x.project_id).collect()).unwrap_or_default()
}

/// Installiert ein Projekt. Mods samt benötigter Abhängigkeiten (ohne Fabric API). Gibt die Dateinamen zurück (Hauptdatei zuerst).
/// `world_dir` ist nur für Data Packs nötig (saves/<Welt>).
pub fn install(inst_dir: &Path, project: &str, mc: &str, ty: PType, world_dir: Option<&Path>) -> Result<Vec<String>> {
    if !valid_id(project) { bail!("Ungültiges Projekt."); }
    if ty != PType::Mod {
        let dir: PathBuf = match ty {
            PType::ResourcePack => inst_dir.join("resourcepacks"),
            PType::Shader => inst_dir.join("shaderpacks"),
            _ => world_dir.ok_or_else(|| anyhow!("Data Packs brauchen eine Welt."))?.join("datapacks"),
        };
        std::fs::create_dir_all(&dir)?;
        let p = plan_file(&best_version(project, mc, ty)?, ty.ext())?;
        fetch_to(&dir, &p)?;
        return Ok(vec![p.name]);
    }
    let dir = inst_dir.join("mods");
    std::fs::create_dir_all(&dir)?;
    let mut have = installed_projects(&dir);
    have.insert(FABRIC_API_ID.to_string());

    let mut plan: Vec<Planned> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    fn visit(pid: &str, version_id: Option<&str>, depth: u32, main: bool, mc: &str, have: &HashSet<String>, seen: &mut HashSet<String>, plan: &mut Vec<Planned>) -> Result<()> {
        if seen.contains(pid) || (!main && have.contains(pid)) || depth > 4 { return Ok(()); }
        seen.insert(pid.to_string());
        let ver = match version_id {
            Some(v) => fetch_json(&format!("{BASE}/version/{v}"))?,
            None => best_version(pid, mc, PType::Mod)?,
        };
        plan.push(plan_file(&ver, ".jar")?);
        for dep in ver["dependencies"].as_array().cloned().unwrap_or_default() {
            if dep["dependency_type"] != "required" { continue; }
            let mut dep_id = dep["project_id"].as_str().map(String::from);
            if dep_id.is_none() {
                if let Some(vid) = dep["version_id"].as_str() {
                    dep_id = fetch_json(&format!("{BASE}/version/{vid}"))?["project_id"].as_str().map(String::from);
                }
            }
            if let Some(d) = dep_id { visit(&d, None, depth + 1, false, mc, have, seen, plan)?; }
        }
        Ok(())
    }
    visit(project, None, 0, true, mc, &have, &mut seen, &mut plan)?;
    for p in &plan { fetch_to(&dir, p)?; }
    Ok(plan.into_iter().map(|p| p.name).collect())
}

fn content_dir(inst_dir: &Path, ty: PType) -> PathBuf {
    inst_dir.join(match ty { PType::ResourcePack => "resourcepacks", PType::Shader => "shaderpacks", PType::DataPack => "datapacks", PType::Mod => "mods" })
}

/// Installierte Dateien eines Typs als (Dateiname ohne ".disabled", deaktiviert?, SHA-1).
fn files_in(dir: &Path, ext: &str) -> Vec<(String, bool, String)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten().filter_map(|e| {
        let full = e.file_name().to_string_lossy().to_string();
        let (name, off) = match full.strip_suffix(".disabled") { Some(n) => (n.to_string(), true), None => (full, false) };
        if !name.to_lowercase().ends_with(ext) { return None; }
        Some((name, off, cached_sha1(&e.path())?))
    }).collect()
}

/// SHA-1 aller installierten Dateien, um die aktive Version in der Liste zu erkennen.
pub fn installed_hashes(inst_dir: &Path, ty: PType) -> HashSet<String> {
    files_in(&content_dir(inst_dir, ty), ty.ext()).into_iter().map(|f| f.2).collect()
}

/// Installiert genau diese Version und ersetzt eine vorhandene desselben Projekts (bleibt ggf. deaktiviert).
/// Gibt die Dateinamen zurück (Hauptdatei zuerst, dann neu installierte Abhängigkeiten).
pub fn install_version(inst_dir: &Path, project: &str, version: &str, mc: &str, ty: PType) -> Result<Vec<String>> {
    if !valid_id(project) || !valid_id(version) { bail!("Ungültige Version."); }
    if ty == PType::DataPack { bail!("Bei Data Packs ist kein Versionswechsel möglich."); }
    let ver = fetch_json(&format!("{BASE}/version/{version}"))?;
    if ver["project_id"].as_str() != Some(project) { bail!("Die Version gehört nicht zu diesem Projekt."); }
    let dir = content_dir(inst_dir, ty);
    std::fs::create_dir_all(&dir)?;
    // erst die alten Dateien bestimmen: ohne Antwort von Modrinth wird nichts angefasst (sonst doppelte Mods)
    let files = files_in(&dir, ty.ext());
    let meta = lookup_meta(&files.iter().map(|f| f.2.clone()).collect::<Vec<_>>())?;
    let old: Vec<_> = files.iter().filter(|f| meta.get(&f.2).is_some_and(|m| m.project_id == project)).collect();
    let p = plan_file(&ver, ty.ext())?;
    // liegt unter dem Namen eine deaktivierte Datei, ohne dass eine aktive existiert, bleibt sie deaktiviert
    let disabled = !old.is_empty() && old.iter().all(|f| f.1);
    fetch_to(&dir, &p)?;
    match old.first() {
        Some(f) => {
            let file = if f.1 { format!("{}.disabled", f.0) } else { f.0.clone() };
            swap_file(&dir, &file, disabled, &p.name)?;
        }
        None => {}
    }
    for f in old.iter().skip(1) {
        let file = if f.1 { format!("{}.disabled", f.0) } else { f.0.clone() };
        if !file.eq_ignore_ascii_case(&p.name) && !(disabled && file.eq_ignore_ascii_case(&format!("{}.disabled", p.name))) {
            std::fs::remove_file(dir.join(file))?;
        }
    }
    let mut out = vec![p.name];
    if ty == PType::Mod {
        let mut have = installed_projects(&dir);
        have.insert(FABRIC_API_ID.to_string());
        have.insert(project.to_string());
        for dep in ver["dependencies"].as_array().cloned().unwrap_or_default() {
            if dep["dependency_type"] != "required" { continue; }
            let Some(pid) = dep["project_id"].as_str() else { continue };
            if have.contains(pid) { continue; }
            out.extend(install(inst_dir, pid, mc, PType::Mod, None)?);
        }
    }
    Ok(out)
}

// ---------- Projektseite ----------

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    /// Markdown-Beschreibung
    pub body: String,
    pub downloads: u64,
    pub followers: u64,
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub client_side: String,
    pub server_side: String,
    /// (Beschriftung, URL)
    pub links: Vec<(String, String)>,
    pub license: String,
    pub updated: u64,
    pub published: u64,
    /// Galerie: (URL, Titel, Beschreibung)
    pub gallery: Vec<(String, String, String)>,
}

pub fn project(id: &str) -> Result<Project> {
    let p = fetch_json(&format!("{BASE}/project/{}", urlencoding::encode(id)))?;
    let mut links = vec![];
    for (key, label) in [("source_url", "Quellcode"), ("issues_url", "Fehler melden"), ("wiki_url", "Wiki"), ("discord_url", "Discord")] {
        if let Some(u) = p[key].as_str().filter(|u| u.starts_with("https://")) { links.push((label.to_string(), u.to_string())); }
    }
    if let Some(d) = p["donation_urls"].as_array() {
        for x in d.iter().take(2) {
            if let Some(u) = x["url"].as_str().filter(|u| u.starts_with("https://")) {
                links.push((x["platform"].as_str().filter(|s| !s.is_empty()).unwrap_or("Spenden").to_string(), u.to_string()));
            }
        }
    }
    Ok(Project {
        id: str_of(&p, "id"),
        slug: str_of(&p, "slug"),
        title: str_of(&p, "title"),
        description: str_of(&p, "description"),
        body: str_of(&p, "body"),
        downloads: p["downloads"].as_u64().unwrap_or(0),
        followers: p["followers"].as_u64().unwrap_or(0),
        icon: p["icon_url"].as_str().filter(|s| !s.is_empty()).map(String::from),
        categories: p["categories"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default(),
        client_side: str_of(&p, "client_side"),
        server_side: str_of(&p, "server_side"),
        links,
        license: p["license"]["id"].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| str_of(&p["license"], "name")),
        updated: parse_ts(p["updated"].as_str().unwrap_or("")),
        published: parse_ts(p["published"].as_str().unwrap_or("")),
        gallery: {
            let mut g: Vec<&Value> = p["gallery"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
            g.sort_by_key(|x| (x["featured"] != true, x["ordering"].as_i64().unwrap_or(0)));
            g.iter().filter_map(|x| Some((x["url"].as_str()?.to_string(), str_of(x, "title"), str_of(x, "description")))).collect()
        },
    })
}

#[derive(Clone, Debug, Default)]
pub struct Ver {
    pub id: String,
    pub sha1: String,
    pub name: String,
    pub number: String,
    /// release | beta | alpha
    pub kind: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub downloads: u64,
    pub published: u64,
    pub file: String,
    pub size: u64,
    /// Markdown
    pub changelog: String,
}

/// Versionen eines Projekts für die Minecraft-Version der Instanz (neueste zuerst).
pub fn versions(project: &str, mc: &str, ty: PType) -> Result<Vec<Ver>> {
    if !valid_id(project) { bail!("Ungültiges Projekt."); }
    let mut list = versions_of(project, mc, Some(ty.loaders()))?;
    if list.is_empty() && ty != PType::Mod { list = versions_of(project, mc, None)?; }
    Ok(list.iter().take(60).map(ver_of).collect())
}

/// Alle Versionen ohne Filter (neueste zuerst), auch die nicht passenden.
pub fn all_versions(project: &str) -> Result<Vec<Ver>> {
    if !valid_id(project) { bail!("Ungültiges Projekt."); }
    let list = fetch_json(&format!("{BASE}/project/{project}/version"))?;
    Ok(list.as_array().map(|a| a.iter().take(200).map(ver_of).collect()).unwrap_or_default())
}

pub fn compatible(v: &Ver, mc: &str, ty: PType) -> bool {
    v.game_versions.iter().any(|g| g == mc) && (ty != PType::Mod || v.loaders.iter().any(|l| ty.loaders().contains(&l.as_str())))
}

fn ver_of(v: &Value) -> Ver {
    let strs = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
        let files = v["files"].as_array().cloned().unwrap_or_default();
        let f = files.iter().find(|f| f["primary"] == true).or_else(|| files.first());
        Ver {
            id: str_of(v, "id"),
            sha1: f.map(|f| str_of(&f["hashes"], "sha1")).unwrap_or_default(),
            name: str_of(v, "name"),
            number: str_of(v, "version_number"),
            kind: str_of(v, "version_type"),
            game_versions: strs(&v["game_versions"]),
            loaders: strs(&v["loaders"]),
            downloads: v["downloads"].as_u64().unwrap_or(0),
            published: parse_ts(v["date_published"].as_str().unwrap_or("")),
            file: f.map(|f| str_of(f, "filename")).unwrap_or_default(),
            size: f.and_then(|f| f["size"].as_u64()).unwrap_or(0),
            changelog: str_of(v, "changelog"),
        }
}

// ---------- Alle Mods aktualisieren ----------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UpdateReport {
    /// Mods, die auf eine neuere Version gewechselt haben
    pub updated: usize,
    /// Mods, bei denen das Update nicht geklappt hat (die alte Version bleibt dann erhalten)
    pub failed: usize,
    /// zusätzlich installierte, jetzt benötigte Abhängigkeiten
    pub deps: usize,
}

/// Aus welchen Kanälen darf aktualisiert werden? Wer eine Release nutzt, bekommt keine Beta.
fn channels_for(current: &str) -> &'static [&'static str] {
    match current {
        "release" => &["release"],
        "beta" => &["release", "beta"],
        _ => &["release", "beta", "alpha"],
    }
}

/// Ist `latest` eine andere, später veröffentlichte Version als `current` und enthält eine andere Datei?
fn is_update(current: &Value, latest: &Value, hash: &str) -> bool {
    if latest["id"].is_null() || latest["id"] == current["id"] { return false; }
    let has_same_file = latest["files"].as_array().map_or(false, |fs| fs.iter().any(|f| f["hashes"]["sha1"].as_str() == Some(hash)));
    if has_same_file { return false; }
    // ISO-8601-Zeitstempel im gleichen Format lassen sich als Text vergleichen
    str_of(latest, "date_published") > str_of(current, "date_published")
}

/// Ersetzt die alte Datei durch die neu geladene. Eine deaktivierte Mod bleibt deaktiviert.
/// Bei einem Fehler wird die neue Datei wieder entfernt, damit nie zwei Versionen nebeneinander liegen.
fn swap_file(dir: &Path, old_file: &str, old_disabled: bool, new_name: &str) -> Result<()> {
    let old_path = dir.join(old_file);
    let new_path = dir.join(new_name);
    let res = (|| -> Result<()> {
        if old_disabled {
            let target = dir.join(format!("{new_name}.disabled"));
            if target.exists() { std::fs::remove_file(&target)?; }
            std::fs::rename(&new_path, &target)?;
            if old_path != target && old_path.exists() { std::fs::remove_file(&old_path)?; }
        } else if !old_file.eq_ignore_ascii_case(new_name) && old_path.exists() {
            std::fs::remove_file(&old_path)?;
        }
        Ok(())
    })();
    if res.is_err() && new_path != old_path { let _ = std::fs::remove_file(&new_path); }
    res.map_err(|e| anyhow!("Die alte Datei {old_file} konnte nicht ersetzt werden: {e}"))
}

/// Lädt eine Mod in der neuen Version, tauscht die Datei aus und installiert neue Pflicht-Abhängigkeiten.
/// Gibt die Anzahl neu installierter Abhängigkeiten zurück.
fn update_one(inst_dir: &Path, dir: &Path, mc: &str, file: &str, enabled: bool, latest: &Value, have: &mut HashSet<String>) -> Result<usize> {
    let p = plan_file(latest, ".jar")?;
    fetch_to(dir, &p)?;
    swap_file(dir, file, !enabled, &p.name)?;
    let mut added = 0;
    for dep in latest["dependencies"].as_array().cloned().unwrap_or_default() {
        if dep["dependency_type"] != "required" { continue; }
        let mut pid = dep["project_id"].as_str().map(String::from);
        if pid.is_none() {
            if let Some(vid) = dep["version_id"].as_str() {
                pid = fetch_json(&format!("{BASE}/version/{vid}")).ok().and_then(|v| v["project_id"].as_str().map(String::from));
            }
        }
        let Some(pid) = pid else { continue };
        if have.contains(&pid) { continue; }
        // Die Mod selbst ist schon aktualisiert; scheitert nur die Abhängigkeit, bleibt das Update gültig.
        match install(inst_dir, &pid, mc, PType::Mod, None) {
            Ok(_) => { have.insert(pid); added += 1; }
            Err(e) => eprintln!("[update] Abhängigkeit {pid}: {e}"),
        }
    }
    Ok(added)
}

/// Prüft alle Mods der Instanz bei Modrinth und wechselt auf die neueste passende Version
/// (Loader und Minecraft-Version der Instanz bleiben gleich). Dateien, die Modrinth nicht kennt, werden übersprungen.
/// `progress` bekommt Statustexte für die Anzeige.
pub fn update_mods(inst_dir: &Path, mc: &str, loader: &str, progress: &dyn Fn(String)) -> Result<UpdateReport> {
    let dir = inst_dir.join("mods");
    let mut files: Vec<(String, bool, String)> = vec![]; // Datei, aktiv, SHA-1
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let l = name.to_lowercase();
            let enabled = l.ends_with(".jar");
            if !(enabled || l.ends_with(".jar.disabled")) || l.starts_with("fabric-api-") { continue; } // Fabric API verwaltet der Launcher selbst
            if let Some(h) = cached_sha1(&e.path()) { files.push((name, enabled, h)); }
        }
    }
    files.sort();
    if files.is_empty() { return Ok(UpdateReport::default()); }

    progress(format!("{} Mods werden geprüft …", files.len()));
    let hashes: Vec<String> = files.iter().map(|f| f.2.clone()).collect::<HashSet<_>>().into_iter().collect();
    let current = post_json(&format!("{BASE}/version_files"), &json!({ "hashes": hashes, "algorithm": "sha1" }))?;
    let current = current.as_object().cloned().unwrap_or_default();

    // je nach Kanal der installierten Version getrennt nach der neuesten Version fragen
    let mut groups: HashMap<&'static [&'static str], Vec<String>> = HashMap::new();
    for h in &hashes {
        if let Some(cur) = current.get(h) { groups.entry(channels_for(cur["version_type"].as_str().unwrap_or(""))).or_default().push(h.clone()); }
    }
    let mut latest: HashMap<String, Value> = HashMap::new();
    for (channels, hs) in groups {
        for part in chunks(&hs, 200) {
            let res = post_json(&format!("{BASE}/version_files/update"), &json!({
                "hashes": part, "algorithm": "sha1", "loaders": [loader], "game_versions": [mc], "version_types": channels,
            }))?;
            if let Some(o) = res.as_object() { for (k, v) in o { latest.insert(k.clone(), v.clone()); } }
        }
    }

    let todo: Vec<(&String, bool, &Value)> = files.iter().filter_map(|(file, enabled, hash)| {
        let (cur, lat) = (current.get(hash)?, latest.get(hash)?);
        is_update(cur, lat, hash).then_some((file, *enabled, lat))
    }).collect();

    let mut have: HashSet<String> = current.values().filter_map(|v| v["project_id"].as_str().map(String::from)).collect();
    have.insert(FABRIC_API_ID.to_string());
    let mut report = UpdateReport::default();
    for (i, (file, enabled, lat)) in todo.iter().enumerate() {
        progress(format!("Update {} von {} wird installiert …", i + 1, todo.len()));
        match update_one(inst_dir, &dir, mc, file, *enabled, lat, &mut have) {
            Ok(deps) => { report.updated += 1; report.deps += deps; }
            Err(e) => { report.failed += 1; eprintln!("[update] {file}: {e}"); }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod update_tests {
    use super::*;

    fn ver(id: &str, date: &str, sha1: &str) -> Value {
        json!({ "id": id, "date_published": date, "version_type": "release", "files": [{ "primary": true, "hashes": { "sha1": sha1 }, "filename": "x.jar" }] })
    }

    #[test]
    fn kanaele() {
        assert_eq!(channels_for("release"), &["release"]);
        assert_eq!(channels_for("beta"), &["release", "beta"]);
        assert_eq!(channels_for("alpha").len(), 3);
        assert_eq!(channels_for("").len(), 3);
    }

    #[test]
    fn update_erkennung() {
        let cur = ver("A", "2025-01-01T10:00:00.000000Z", "aaa");
        assert!(is_update(&cur, &ver("B", "2025-03-01T10:00:00.000000Z", "bbb"), "aaa"));
        assert!(!is_update(&cur, &ver("A", "2025-01-01T10:00:00.000000Z", "aaa"), "aaa")); // gleiche Version
        assert!(!is_update(&cur, &ver("B", "2024-12-01T10:00:00.000000Z", "bbb"), "aaa")); // älter
        assert!(!is_update(&cur, &ver("B", "2025-03-01T10:00:00.000000Z", "aaa"), "aaa")); // gleiche Datei
        assert!(!is_update(&cur, &json!({}), "aaa"));
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("crafter-upd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn datei_tausch_aktiv() {
        let d = tmp("on");
        std::fs::write(d.join("mod-1.0.jar"), b"alt").unwrap();
        std::fs::write(d.join("mod-2.0.jar"), b"neu").unwrap();
        swap_file(&d, "mod-1.0.jar", false, "mod-2.0.jar").unwrap();
        assert!(!d.join("mod-1.0.jar").exists());
        assert_eq!(std::fs::read(d.join("mod-2.0.jar")).unwrap(), b"neu");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn datei_tausch_deaktiviert_bleibt_deaktiviert() {
        let d = tmp("off");
        std::fs::write(d.join("mod-1.0.jar.disabled"), b"alt").unwrap();
        std::fs::write(d.join("mod-2.0.jar"), b"neu").unwrap();
        swap_file(&d, "mod-1.0.jar.disabled", true, "mod-2.0.jar").unwrap();
        assert!(!d.join("mod-1.0.jar.disabled").exists());
        assert!(!d.join("mod-2.0.jar").exists());
        assert_eq!(std::fs::read(d.join("mod-2.0.jar.disabled")).unwrap(), b"neu");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gleicher_dateiname_bleibt_erhalten() {
        let d = tmp("same");
        std::fs::write(d.join("mod.jar"), b"neu").unwrap(); // wurde beim Laden überschrieben
        swap_file(&d, "mod.jar", false, "mod.jar").unwrap();
        assert_eq!(std::fs::read(d.join("mod.jar")).unwrap(), b"neu");
        let _ = std::fs::remove_dir_all(&d);
    }
}
