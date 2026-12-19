//! HTTP, Downloads, Prüfsummen, JSON-Helfer (entspricht src/launcher/util.js).

use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

pub const USER_AGENT: &str = "CrafterLauncher/0.5 (Minecraft launcher for CrafterClient)";

/// Kurze, verständliche Beschreibung eines Netzwerkfehlers.
pub fn net_err(e: &reqwest::Error) -> String {
    if e.is_timeout() { "Zeitüberschreitung".into() }
    else if e.is_connect() { "Verbindung fehlgeschlagen".into() }
    else { e.to_string().split(" for url").next().unwrap_or("Fehler").to_string() }
}

pub fn client() -> &'static reqwest::blocking::Client {
    static C: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(15))
            .build()
            .expect("HTTP-Client")
    })
}

/// Fehler mit HTTP-Status (für Fabric: 400/404 = "nicht unterstützt").
#[derive(Debug)]
pub struct HttpStatus(pub u16, pub String);
impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {} bei {}", self.0, self.1)
    }
}
impl std::error::Error for HttpStatus {}

pub fn http_get(url: &str) -> Result<reqwest::blocking::Response> {
    let res = client()
        .get(url)
        .send()
        .map_err(|e| anyhow!("Keine Verbindung zu {url} ({})", net_err(&e)))?;
    if !res.status().is_success() {
        return Err(HttpStatus(res.status().as_u16(), url.to_string()).into());
    }
    Ok(res)
}

pub fn fetch_json(url: &str) -> Result<Value> {
    Ok(http_get(url)?.json()?)
}

#[allow(dead_code)]
pub fn post_json(url: &str, body: &Value) -> Result<Value> {
    let res = client()
        .post(url)
        .json(body)
        .send()
        .map_err(|e| anyhow!("Keine Verbindung zu {url} ({e})"))?;
    if !res.status().is_success() {
        bail!("HTTP {} bei {url}", res.status().as_u16());
    }
    Ok(res.json()?)
}

pub fn sha1_file(file: &Path) -> Result<String> {
    let mut f = fs::File::open(file)?;
    let mut h = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn file_ok(file: &Path, sha1: Option<&str>, size: Option<u64>) -> bool {
    let Ok(st) = fs::metadata(file) else { return false };
    if let Some(s) = size {
        if s > 0 && st.len() != s {
            return false;
        }
    }
    if let Some(h) = sha1 {
        return sha1_file(file).map(|x| x == h).unwrap_or(false);
    }
    st.len() > 0
}

#[derive(Default, Clone)]
pub struct DlOpts<'a> {
    pub sha1: Option<&'a str>,
    pub size: Option<u64>,
}

/// Lädt eine Datei herunter (überspringt sie, wenn sie schon korrekt vorhanden ist).
/// `on_bytes(empfangen, gesamt)`. Gibt `true` zurück, wenn wirklich geladen wurde.
pub fn download(
    url: &str,
    dest: &Path,
    opts: &DlOpts,
    on_bytes: Option<&dyn Fn(u64, u64)>,
) -> Result<bool> {
    if file_ok(dest, opts.sha1, opts.size) {
        return Ok(false);
    }
    if let Some(p) = dest.parent() {
        fs::create_dir_all(p)?;
    }
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".part");
    let tmp = std::path::PathBuf::from(tmp);

    let mut last: Option<anyhow::Error> = None;
    for _ in 0..3 {
        let attempt = (|| -> Result<()> {
            let mut res = http_get(url)?;
            let total = res.content_length().unwrap_or(0);
            let mut out = fs::File::create(&tmp)?;
            let mut buf = [0u8; 64 * 1024];
            let mut got = 0u64;
            loop {
                let n = res.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                got += n as u64;
                if let Some(cb) = on_bytes {
                    cb(got, total);
                }
            }
            out.flush()?;
            drop(out);
            if let Some(h) = opts.sha1 {
                if sha1_file(&tmp)? != h {
                    bail!("Prüfsumme stimmt nicht: {url}");
                }
            }
            fs::rename(&tmp, dest)?;
            Ok(())
        })();
        match attempt {
            Ok(()) => return Ok(true),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                last = Some(e);
            }
        }
    }
    Err(last.unwrap())
}

/// Arbeitet `items` mit höchstens `limit` Threads ab; beim ersten Fehler wird abgebrochen.
pub fn run_pool<T: Sync>(
    items: &[T],
    limit: usize,
    worker: impl Fn(&T) -> Result<()> + Sync,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let first_err: std::sync::Mutex<Option<anyhow::Error>> = std::sync::Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..limit.min(items.len()).max(1) {
            s.spawn(|| loop {
                if failed.load(Ordering::Relaxed) {
                    return;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    return;
                }
                if let Err(e) = worker(&items[i]) {
                    failed.store(true, Ordering::Relaxed);
                    let mut g = first_err.lock().unwrap();
                    if g.is_none() {
                        *g = Some(e);
                    }
                    return;
                }
            });
        }
    });
    match first_err.into_inner().unwrap() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

pub fn write_json(file: &Path, data: &Value) -> Result<()> {
    if let Some(p) = file.parent() {
        fs::create_dir_all(p)?;
    }
    fs::write(file, serde_json::to_vec(data)?)?;
    Ok(())
}

pub fn read_json_safe(file: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

/// Öffnet eine Adresse im Standardbrowser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let mut c = std::process::Command::new("rundll32");
        let _ = crate::java::quiet(c.arg("url.dll,FileProtocolHandler").arg(url)).spawn();
    }
    #[cfg(target_os = "macos")]
    { let _ = std::process::Command::new("open").arg(url).spawn(); }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    { let _ = std::process::Command::new("xdg-open").arg(url).spawn(); }
}
