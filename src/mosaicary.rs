//! Mosaicary-Katalog (https://mosaicary.com/developers): offene, schreibgeschützte API für Skins.
//! Umgesetzt nach deren Anleitung „A skin catalogue on the API, step by step“:
//!  - Liste: `GET /api/skins?per=24&size=64` (nur 64×64/64×32, die Mojang annimmt), weitere Seiten über `next`
//!  - Suche `q` nach kurzer Pause, Filter `arms`, `category`, `sort`, `tag`/`tags=all`
//!  - Listenbild ist `picture` (256 px), NIE `png`: die Skin-Datei zählt als Download (50 pro Adresse und Tag)
//!  - `png` wird erst geladen, wenn jemand den Skin wählt
//!  - Bilder werden nach vollständiger Adresse (mit `?v=`) dauerhaft zwischengespeichert, Listen 60 s
//!  - `User-Agent` mit Programmname und Adresse
use crate::skinstore::sha256_hex;
use crate::util::client;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const BASE: &str = "https://mosaicary.com";
/// Programmname + Adresse, damit Mosaicary den Betreiber vor Änderungen erreichen kann.
pub const USER_AGENT: &str = "CrafterLauncher/0.7.0 (+https://github.com/crafterjanyt/crafter-news)";
pub const PER_PAGE: u32 = 24;
const LIST_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    pub q: String,
    pub arms: Option<String>,     // classic | slim
    pub category: Option<String>, // girls | boys | characters | creatures
    pub sort: String,             // new | popular | downloads
    pub tags: Vec<String>,        // bis zu 10
    pub all_tags: bool,
}

#[derive(Clone, Debug)]
pub struct MSkin {
    pub id: String,
    pub name: String,
    /// Die eine Namenszeile der Karte (Zeichner bzw. Spieler); `None` = nichts anzeigen
    pub by: Option<String>,
    pub picture: String,
    pub arms: String,
    pub png: String,
    pub page: String,
    pub license: Option<String>,
    pub author: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Page { pub total: u64, pub next: Option<String>, pub skins: Vec<MSkin> }

/// `429`: zu viele Abrufe – `retry_after` in Sekunden
#[derive(Debug)]
pub struct RateLimited { pub retry_after: u64, pub code: String }
impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.code == "files_today" {
            write!(f, "Für heute sind die Skin-Downloads bei Mosaicary aufgebraucht (50 pro Tag). Versuche es morgen wieder.")
        } else {
            write!(f, "Mosaicary bekommt gerade zu viele Anfragen. Bitte warte {} Sekunden.", self.retry_after.max(1))
        }
    }
}
impl std::error::Error for RateLimited {}

pub fn list_url(q: &Query) -> String {
    let mut u = url::Url::parse(&format!("{BASE}/api/skins")).unwrap();
    {
        let mut p = u.query_pairs_mut();
        p.append_pair("per", &PER_PAGE.to_string());
        p.append_pair("size", "64"); // nur Größen, die Mojang annimmt
        if !q.q.trim().is_empty() { p.append_pair("q", q.q.trim()); }
        if let Some(a) = &q.arms { p.append_pair("arms", a); }
        if let Some(c) = &q.category { p.append_pair("category", c); }
        if !q.sort.is_empty() && q.sort != "new" { p.append_pair("sort", &q.sort); }
        if !q.tags.is_empty() {
            p.append_pair("tag", &q.tags.iter().take(10).cloned().collect::<Vec<_>>().join(","));
            if q.all_tags && q.tags.len() > 1 { p.append_pair("tags", "all"); }
        }
    }
    u.to_string()
}

fn request(url: &str, secs: u64) -> Result<reqwest::blocking::Response> {
    // Nur Adressen von mosaicary.com (Folgeadressen aus `next` werden nicht blind übernommen)
    let u = url::Url::parse(url).map_err(|_| anyhow!("Ungültige Adresse."))?;
    if u.host_str() != Some("mosaicary.com") || u.scheme() != "https" { bail!("Unerwartete Adresse von Mosaicary."); }
    let res = client().get(url).header("User-Agent", USER_AGENT).timeout(Duration::from_secs(secs)).send()
        .map_err(|e| anyhow!("Keine Verbindung zu Mosaicary ({}).", crate::util::net_err(&e)))?;
    let st = res.status().as_u16();
    if st == 429 {
        let ra = res.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(30);
        let code = res.json::<Value>().ok().and_then(|v| v["no"].as_str().map(String::from)).unwrap_or_default();
        return Err(RateLimited { retry_after: ra, code }.into());
    }
    if !res.status().is_success() { bail!("Mosaicary antwortet mit Fehler {st}."); }
    Ok(res)
}

fn s(v: &Value) -> Option<String> { v.as_str().map(String::from) }

pub fn parse_page(v: &Value) -> Page {
    let skins = v["skins"].as_array().map(|a| a.iter().filter_map(|x| {
        let id = s(&x["id"])?;
        if id.len() != 12 || !id.chars().all(|c| c.is_ascii_alphanumeric()) { return None; }
        Some(MSkin {
            name: s(&x["name"]).unwrap_or_else(|| "Skin".into()),
            by: s(&x["by"]),
            // `picture` ist das empfohlene Listenbild; ersatzweise `render`
            picture: s(&x["picture"]).or_else(|| s(&x["render"]))?,
            arms: if x["arms"] == "slim" { "slim" } else { "classic" }.into(),
            png: s(&x["png"]).unwrap_or_else(|| format!("{BASE}/api/skins/{id}.png")),
            page: s(&x["page"]).unwrap_or_else(|| format!("{BASE}/models/{id}")),
            license: s(&x["license"]),
            author: s(&x["author"]["name"]),
            id,
        })
    }).collect()).unwrap_or_default();
    Page { total: v["total"].as_u64().unwrap_or(0), next: s(&v["next"]), skins }
}

fn cache() -> &'static Mutex<HashMap<String, (Instant, Page)>> {
    static C: OnceLock<Mutex<HashMap<String, (Instant, Page)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Eine Seite der Liste (60 s im Speicher gehalten, jede vollständige Frage für sich)
pub fn fetch_page(url: &str) -> Result<Page> {
    if let Some((t, p)) = cache().lock().unwrap().get(url) { if t.elapsed() < LIST_TTL { return Ok(p.clone()); } }
    let page = parse_page(&request(url, 15)?.json::<Value>()?);
    let mut c = cache().lock().unwrap();
    if c.len() > 80 { c.clear(); }
    c.insert(url.to_string(), (Instant::now(), page.clone()));
    Ok(page)
}

/// Alle Tags (häufigste zuerst, höchstens 300), nur für 64er-Skins gezählt
pub fn fetch_tags() -> Result<Vec<(String, u64)>> {
    let v: Value = request(&format!("{BASE}/api/skins/tags?size=64"), 15)?.json()?;
    Ok(v["tags"].as_array().map(|a| a.iter().filter_map(|t| Some((s(&t["tag"])?, t["count"].as_u64().unwrap_or(0)))).collect()).unwrap_or_default())
}

fn pic_dir() -> PathBuf { crate::paths::game_dir().join(".internal").join("mosaicary") }

/// Bild laden; die Adresse enthält die Version (`?v=`), der Inhalt ändert sich nie: dauerhaft auf der Platte behalten.
pub fn fetch_picture(url: &str) -> Result<Vec<u8>> {
    let file = pic_dir().join(format!("{}.png", sha256_hex(url.as_bytes())));
    if let Ok(b) = fs::read(&file) { if !b.is_empty() { return Ok(b); } }
    let bytes = request(url, 20)?.bytes()?.to_vec();
    if bytes.len() > 4_000_000 { bail!("Bild zu groß."); }
    let _ = fs::create_dir_all(pic_dir());
    let _ = fs::write(&file, &bytes);
    Ok(bytes)
}

/// Skin-Datei laden – zählt bei Mosaicary als Download, deshalb nur, wenn jemand den Skin wählt.
pub fn download_png(skin: &MSkin) -> Result<Vec<u8>> {
    let b = request(&skin.png, 30)?.bytes()?.to_vec();
    crate::skinstore::check_png(&b)?;
    Ok(b)
}

/// Banner für die Namensnennung (einmal auf dem Katalog-Bildschirm)
pub fn banner_url(light: bool) -> String { format!("{BASE}/brand/banners/mosaicary-728x90-{}-en.png", if light { "light" } else { "dark" }) }
pub const CREDIT_LINK: &str = "https://mosaicary.com/en/skins?from=crafterlauncher";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_building() {
        let q = Query { q: " blue hoodie ".into(), arms: Some("slim".into()), category: Some("boys".into()), sort: "popular".into(), tags: vec!["hoodie".into(), "blue".into()], all_tags: true };
        let u = url::Url::parse(&list_url(&q)).unwrap();
        let get = |k: &str| u.query_pairs().find(|(a, _)| a == k).map(|(_, v)| v.to_string());
        assert_eq!(get("per").as_deref(), Some("24"));
        assert_eq!(get("size").as_deref(), Some("64")); // nur 64er
        assert_eq!(get("q").as_deref(), Some("blue hoodie"));
        assert_eq!(get("arms").as_deref(), Some("slim"));
        assert_eq!(get("tag").as_deref(), Some("hoodie,blue"));
        assert_eq!(get("tags").as_deref(), Some("all"));
        // Standardsortierung wird nicht mitgeschickt
        assert!(get("sort").as_deref() == Some("popular"));
        let u2 = url::Url::parse(&list_url(&Query { sort: "new".into(), ..Default::default() })).unwrap();
        assert!(!u2.query().unwrap().contains("sort") && !u2.query().unwrap().contains("tag"));
    }

    #[test]
    fn parses_documented_example() {
        // Beispielantwort aus der Mosaicary-Referenz
        let v: Value = serde_json::from_str(r#"{"total":1,"page":1,"per":48,"pages":1,"next":null,"skins":[{"id":"9kPQ3TKUhrI8","name":"Blue hoodie","by":"Someone",
            "picture":"https://mosaicary.com/api/skins/9kPQ3TKUhrI8/render.png?v=1.1","render":"https://mosaicary.com/api/skins/9kPQ3TKUhrI8/render.png?v=1.1","live":null,
            "arms":"slim","width":64,"height":64,"png":"https://mosaicary.com/api/skins/9kPQ3TKUhrI8.png","page":"https://mosaicary.com/models/9kPQ3TKUhrI8",
            "author":{"name":"Someone","url":"https://example.com/someone"},"authorUnknown":false,"license":"cc-by","found":false},
            {"id":"kaputt","name":"zu kurze ID","picture":"x"}]}"#).unwrap();
        let p = parse_page(&v);
        assert_eq!(p.total, 1);
        assert!(p.next.is_none());
        assert_eq!(p.skins.len(), 1); // ungültige ID wird verworfen
        let s = &p.skins[0];
        assert_eq!((s.name.as_str(), s.by.as_deref(), s.arms.as_str(), s.license.as_deref(), s.author.as_deref()), ("Blue hoodie", Some("Someone"), "slim", Some("cc-by"), Some("Someone")));
        assert!(s.picture.contains("render.png?v=1.1"));
    }

    #[test]
    fn found_skin_has_no_by_and_foreign_hosts_are_refused() {
        let v: Value = serde_json::from_str(r#"{"skins":[{"id":"AbCdEf123456","name":"x","by":null,"picture":"https://mosaicary.com/p.png"}]}"#).unwrap();
        assert!(parse_page(&v).skins[0].by.is_none());
        assert!(request("https://evil.example/api/skins", 1).is_err());
        assert!(request("http://mosaicary.com/api/skins", 1).is_err());
    }
}
