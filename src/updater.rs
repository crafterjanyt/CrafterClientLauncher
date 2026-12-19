//! Auto-Updater: prüft die GitHub-Releases von crafterjanyt/CrafterClientLauncher,
//! lädt den Installer (Inno Setup) herunter und startet ihn still.
//!
//! Erwartet pro Release (`releases/latest`):
//!   - Tag `v0.7.1` (oder `0.7.1`)
//!   - als Datei angehängt: `CrafterLauncher-Setup-0.7.1.exe`
use crate::{config, util};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const API_URL: &str = "https://api.github.com/repos/crafterjanyt/CrafterClientLauncher/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/crafterjanyt/CrafterClientLauncher/releases/latest";
const DL_PREFIX: &str = "https://github.com/crafterjanyt/CrafterClientLauncher/releases/download/";
/// Obergrenze für den Installer (Schutz vor falschen Dateien)
const MAX_SIZE: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub name: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 aus dem GitHub-Asset (`digest`), falls vorhanden
    pub sha256: Option<String>,
}

pub enum Event {
    UpToDate,
    Found(String),
    Ready { version: String, path: PathBuf },
    Failed(String),
}

/// "v0.7.1" / "0.7.1-beta" -> [0, 7, 1]
pub fn parse_version(s: &str) -> Option<Vec<u64>> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let parts: Option<Vec<u64>> = core.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty())
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    let (Some(mut r), Some(mut l)) = (parse_version(remote), parse_version(local)) else { return false };
    let n = r.len().max(l.len());
    r.resize(n, 0);
    l.resize(n, 0);
    r > l
}

/// Kommt `ver` als eigene Versionsnummer im Dateinamen vor? ("…-0.7.1.exe" passt auf "0.7.1", "…-0.7.10.exe" nicht)
fn has_version(name: &str, ver: &str) -> bool {
    let n = name.to_lowercase();
    let v = ver.to_lowercase();
    if v.is_empty() { return false; }
    let mut from = 0;
    while let Some(i) = n[from..].find(&v) {
        let start = from + i;
        let end = start + v.len();
        let before_ok = n[..start].chars().next_back().map_or(true, |c| !c.is_ascii_digit());
        let rest = &n[end..];
        let mut it = rest.chars();
        let after_ok = match it.next() {
            None => true,
            Some(c) if c.is_ascii_digit() => false,
            Some('.') => !it.next().map_or(false, |c| c.is_ascii_digit()), // "0.7.1.2" ist eine andere Version
            Some(_) => true,
        };
        if before_ok && after_ok { return true; }
        from = start + 1;
        if from >= n.len() { break; }
    }
    false
}

/// Wählt aus der API-Antwort das neueste Release samt Installer-Datei.
pub fn pick(json: &Value) -> Option<Release> {
    if json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) { return None; }
    let tag = json["tag_name"].as_str()?;
    parse_version(tag)?;
    let assets = json["assets"].as_array()?;
    // Nur ein Installer, dessen Dateiname die Version des Releases enthält. So kann eine versehentlich
    // angehängte alte Datei (z. B. ...-0.7.0.exe in Release 0.7.1) keine Update-Schleife auslösen.
    let ver = tag.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?.to_string();
    let exes = || assets.iter().filter(|a| a["name"].as_str().map_or(false, |n| n.to_lowercase().ends_with(".exe") && has_version(n, &ver)));
    let a = exes().find(|a| a["name"].as_str().map_or(false, |n| n.to_lowercase().contains("setup"))).or_else(|| exes().next())?;
    let url = a["browser_download_url"].as_str()?;
    if !url.starts_with(DL_PREFIX) { return None; } // nur Dateien aus diesem Repo
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        name: a["name"].as_str()?.to_string(),
        url: url.to_string(),
        size: a["size"].as_u64().unwrap_or(0),
        sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| h.to_lowercase()),
    })
}

/// Fragt GitHub: `Some(release)`, wenn eine neuere Version als die laufende existiert.
pub fn check() -> Result<Option<Release>> {
    let res = util::client()
        .get(API_URL)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| anyhow!("Keine Verbindung zu GitHub ({})", util::net_err(&e)))?;
    let st = res.status();
    if st.as_u16() == 404 { return Ok(None); } // noch kein Release veröffentlicht
    if !st.is_success() { bail!("GitHub antwortet mit HTTP {st}"); }
    let json: Value = res.json().map_err(|e| anyhow!("Antwort von GitHub nicht lesbar: {e}"))?;
    Ok(pick(&json).filter(|r| is_newer(&r.version, config::LAUNCHER_VERSION)))
}

fn update_dir() -> PathBuf { std::env::temp_dir().join("CrafterLauncher-Update") }

/// Nur harmlose Zeichen im Dateinamen
fn safe_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    if s.to_lowercase().ends_with(".exe") { s } else { format!("{s}.exe") }
}

/// Lädt den Installer herunter und prüft Größe und SHA-256.
pub fn download(rel: &Release) -> Result<PathBuf> {
    let dir = update_dir();
    fs::create_dir_all(&dir)?;
    let dest = dir.join(safe_name(&rel.name));
    let tmp = dir.join(format!("{}.part", safe_name(&rel.name)));
    let attempt = || -> Result<()> {
        let mut res = util::http_get(&rel.url)?;
        let mut out = fs::File::create(&tmp)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut got = 0u64;
        loop {
            let n = res.read(&mut buf)?;
            if n == 0 { break; }
            got += n as u64;
            if got > MAX_SIZE { bail!("Installer ist unerwartet groß"); }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
        }
        out.flush()?;
        if rel.size > 0 && got != rel.size { bail!("Download unvollständig ({got} von {} Bytes)", rel.size); }
        if let Some(h) = &rel.sha256 {
            if &hex::encode(hasher.finalize()) != h { bail!("Prüfsumme des Updates stimmt nicht"); }
        }
        Ok(())
    };
    let mut last = None;
    for _ in 0..3 {
        match attempt() {
            Ok(()) => { fs::rename(&tmp, &dest)?; return Ok(dest); }
            Err(e) => { let _ = fs::remove_file(&tmp); last = Some(e); }
        }
    }
    Err(last.unwrap())
}

/// Räumt Installer früherer Updates weg (best effort).
fn cleanup() { let _ = fs::remove_dir_all(update_dir()); }

/// Startet den Installer still und getrennt vom Launcher. Danach muss sich der Launcher beenden.
#[cfg(windows)]
pub fn install(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    std::process::Command::new(path)
        .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NOCANCEL", "/CLOSEAPPLICATIONS", "/NORESTART", "/UPDATE=1"])
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map_err(|e| anyhow!("Installer konnte nicht gestartet werden: {e}"))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn install(_path: &Path) -> Result<()> {
    bail!("Automatische Installation gibt es nur unter Windows")
}

/// Kompletter Ablauf im Hintergrund-Thread: prüfen, herunterladen, melden.
pub fn run(send: &dyn Fn(Event)) {
    cleanup();
    match check() {
        Ok(None) => send(Event::UpToDate),
        Ok(Some(rel)) => {
            send(Event::Found(rel.version.clone()));
            match download(&rel) {
                Ok(path) => send(Event::Ready { version: rel.version, path }),
                Err(e) => send(Event::Failed(e.to_string())),
            }
        }
        Err(e) => send(Event::Failed(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versionen_vergleichen() {
        assert!(is_newer("0.7.1", "0.7.0"));
        assert!(is_newer("v0.8.0", "0.7.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0")); // numerisch, nicht als Text
        assert!(!is_newer("0.7.0", "0.7.0"));
        assert!(!is_newer("0.7.0", "0.7.1"));
        assert!(!is_newer("0.7.0.0", "0.7.0"));
        assert!(!is_newer("kaputt", "0.7.0"));
    }

    fn rel(tag: &str, asset: &str, url: &str) -> Value {
        json!({ "tag_name": tag, "draft": false, "prerelease": false, "assets": [
            { "name": "source.zip", "browser_download_url": format!("{DL_PREFIX}{tag}/source.zip"), "size": 1 },
            { "name": asset, "browser_download_url": url, "size": 1234, "digest": "sha256:ABCDEF" } ] })
    }

    #[test]
    fn release_wird_gewaehlt() {
        let url = format!("{DL_PREFIX}v0.7.1/CrafterLauncher-Setup-0.7.1.exe");
        let r = pick(&rel("v0.7.1", "CrafterLauncher-Setup-0.7.1.exe", &url)).unwrap();
        assert_eq!(r.version, "0.7.1");
        assert_eq!(r.name, "CrafterLauncher-Setup-0.7.1.exe");
        assert_eq!(r.size, 1234);
        assert_eq!(r.sha256.as_deref(), Some("abcdef"));
    }

    #[test]
    fn fremde_urls_und_vorabversionen_werden_abgelehnt() {
        assert!(pick(&rel("v0.7.1", "x-Setup.exe", "https://evil.example/x-Setup.exe")).is_none());
        let mut j = rel("v0.7.1", "x-Setup.exe", &format!("{DL_PREFIX}v0.7.1/x-Setup.exe"));
        j["prerelease"] = json!(true);
        assert!(pick(&j).is_none());
        assert!(pick(&json!({ "tag_name": "v0.7.1", "assets": [] })).is_none());
    }

    #[test]
    fn nur_installer_mit_passender_version() {
        // Release v0.7.1 mit versehentlich angehängter alter 0.7.0-Datei: es zählt nur die 0.7.1
        let base = |n: &str| json!({ "name": n, "browser_download_url": format!("{DL_PREFIX}v0.7.1/{n}"), "size": 10, "digest": "sha256:aa" });
        let j = json!({ "tag_name": "v0.7.1", "draft": false, "prerelease": false, "assets": [
            base("CrafterLauncher-Setup-0.7.0.exe"), base("CrafterLauncher-Setup-0.7.1.exe") ] });
        assert_eq!(pick(&j).unwrap().name, "CrafterLauncher-Setup-0.7.1.exe");
        // nur die alte Datei vorhanden: gar kein Update (statt Schleife)
        let j = json!({ "tag_name": "v0.7.1", "assets": [ base("CrafterLauncher-Setup-0.7.0.exe") ] });
        assert!(pick(&j).is_none());
        // 0.7.10 ist nicht 0.7.1
        let j = json!({ "tag_name": "v0.7.1", "assets": [ base("CrafterLauncher-Setup-0.7.10.exe") ] });
        assert!(pick(&j).is_none());
        assert!(has_version("CrafterLauncher-Setup-0.7.1.exe", "0.7.1"));
        assert!(!has_version("CrafterLauncher-Setup-10.7.1.exe", "0.7.1"));
        assert!(!has_version("CrafterLauncher-Setup-0.7.1.2.exe", "0.7.1"));
    }

    #[test]
    fn dateiname_wird_bereinigt() {
        assert_eq!(safe_name("..\\evil name.exe"), ".._evil_name.exe");
        assert_eq!(safe_name("setup"), "setup.exe");
    }
}
