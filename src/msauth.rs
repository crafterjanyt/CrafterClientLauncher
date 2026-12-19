//! Microsoft-/Xbox-/Minecraft-Anmeldung (entspricht src/launcher/msauth.js).
//!  - Browser (Standard): Autorisierungscode mit PKCE, Umleitung an eine kurzlebige lokale Adresse.
//!  - Gerätecode (Ausweichlösung): Code auf microsoft.com/link eingeben.
use crate::config;
use crate::util::client;
use anyhow::{anyhow, bail, Result};
use base64::{engine::general_purpose::STANDARD as B64, engine::general_purpose::URL_SAFE_NO_PAD as B64URL, Engine};
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const TENANT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Anmeldung abgebrochen.") }
}
impl std::error::Error for Cancelled {}

/// Die gespeicherte Anmeldung ist abgelaufen/widerrufen: es muss neu angemeldet werden.
#[derive(Debug)]
pub struct Expired(pub String);
impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.0) }
}
impl std::error::Error for Expired {}

#[derive(Clone, Debug)]
pub struct Skin { pub url: String, pub variant: String }

#[derive(Clone, Debug)]
pub struct Profile {
    pub uuid: String,
    pub name: String,
    pub skin: Option<Skin>,
    #[allow(dead_code)] // Mojang-Capes: Etappe 4
    pub capes: Vec<Value>,
}

pub struct LoginResult { pub profile: Profile, pub refresh_token: Option<String> }

pub struct Session { pub mc_token: String, pub profile: Profile, pub refresh_token: String }

#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)] // Gerätecode: nicht mehr über die Oberfläche erreichbar
pub enum Method { Browser, Code }

fn first_line(s: &str) -> String { s.split('\r').next().unwrap_or(s).to_string() }

fn host(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| url.into())
}

enum Body<'a> { None, Form(&'a [(&'a str, &'a str)]), Json(&'a Value) }

fn request(method: &str, url: &str, body: Body, bearer: Option<&str>) -> Result<(u16, Option<Value>)> {
    let mut rb = if method == "POST" { client().post(url) } else { client().get(url) };
    rb = rb.timeout(Duration::from_secs(30)).header("Accept", "application/json");
    if let Some(t) = bearer { rb = rb.bearer_auth(t); }
    rb = match body { Body::None => rb, Body::Form(f) => rb.form(f), Body::Json(j) => rb.json(j) };
    let res = rb.send().map_err(|e| anyhow!("Keine Verbindung zu {} ({})", host(url), crate::util::net_err(&e)))?;
    let status = res.status().as_u16();
    Ok((status, res.json::<Value>().ok()))
}

fn err_desc(body: &Option<Value>) -> Option<String> {
    body.as_ref().and_then(|b| b["error_description"].as_str()).map(first_line)
}

fn check_client_id() -> Result<()> {
    let id = config::MS_CLIENT_ID;
    if id.is_empty() || id.starts_with("00000000-") {
        bail!("Es ist noch keine Microsoft-App-ID eingetragen (MS_CLIENT_ID in src/config.rs).");
    }
    Ok(())
}

fn sleep_cancellable(total: Duration, cancel: &AtomicBool) -> Result<()> {
    let end = Instant::now() + total;
    while Instant::now() < end {
        if cancel.load(Ordering::Relaxed) { return Err(Cancelled.into()); }
        std::thread::sleep(Duration::from_millis(100).min(end - Instant::now()));
    }
    if cancel.load(Ordering::Relaxed) { return Err(Cancelled.into()); }
    Ok(())
}

// ---------- Gerätecode ----------
pub struct DeviceCode { pub device_code: String, pub user_code: String, pub verification_uri: String, pub expires_in: u64, pub interval: u64 }

fn start_device_code() -> Result<DeviceCode> {
    check_client_id()?;
    let (status, body) = request("POST", &format!("{TENANT}/devicecode"),
        Body::Form(&[("client_id", config::MS_CLIENT_ID), ("scope", SCOPE)]), None)?;
    let b = body.clone().unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        bail!("{}", err_desc(&body).unwrap_or_else(|| format!("Microsoft-Anmeldung nicht möglich (HTTP {status}).")));
    }
    Ok(DeviceCode {
        device_code: b["device_code"].as_str().unwrap_or("").into(),
        user_code: b["user_code"].as_str().unwrap_or("").into(),
        verification_uri: b["verification_uri"].as_str().unwrap_or("https://microsoft.com/link").into(),
        expires_in: b["expires_in"].as_u64().unwrap_or(900),
        interval: b["interval"].as_u64().unwrap_or(5),
    })
}

fn poll_token(dc: &DeviceCode, cancel: &AtomicBool) -> Result<Value> {
    let until = Instant::now() + Duration::from_secs(dc.expires_in);
    let mut interval = dc.interval.max(1) * 1000;
    while Instant::now() < until {
        sleep_cancellable(Duration::from_millis(interval), cancel)?;
        let (_, body) = request("POST", &format!("{TENANT}/token"), Body::Form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", config::MS_CLIENT_ID), ("device_code", &dc.device_code),
        ]), None)?;
        if let Some(b) = &body {
            if b["access_token"].is_string() { return Ok(b.clone()); }
            match b["error"].as_str() {
                Some("authorization_pending") => {}
                Some("slow_down") => interval += 5000,
                Some("authorization_declined") => bail!("Die Anmeldung wurde abgelehnt."),
                Some("expired_token") => bail!("Der Code ist abgelaufen. Bitte starte die Anmeldung neu."),
                _ => bail!("{}", err_desc(&body).unwrap_or_else(|| "Microsoft-Anmeldung fehlgeschlagen.".into())),
            }
        }
    }
    bail!("Der Code ist abgelaufen. Bitte starte die Anmeldung neu.")
}

// ---------- Xbox / Minecraft ----------
fn xerr_text(code: u64) -> Option<&'static str> {
    Some(match code {
        2148916233 => "Dieses Microsoft-Konto hat kein Xbox-Profil. Erstelle eines auf xbox.com und versuche es erneut.",
        2148916235 => "Xbox Live ist in deinem Land nicht verfügbar.",
        2148916236 | 2148916237 => "Für dieses Konto ist eine Altersprüfung nötig (xbox.com).",
        2148916238 => "Dieses Konto gehört zu einem Kind und muss erst einer Familie hinzugefügt werden (xbox.com).",
        _ => return None,
    })
}

/// Microsoft-Token -> Xbox Live -> XSTS -> Minecraft-Token
fn minecraft_token(ms_token: &str) -> Result<String> {
    let (st, xbl) = request("POST", "https://user.auth.xboxlive.com/user/authenticate", Body::Json(&json!({
        "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_token}") },
        "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT"
    })), None)?;
    if !(200..300).contains(&st) { bail!("Xbox-Anmeldung fehlgeschlagen (HTTP {st})."); }
    let xbl_token = xbl.as_ref().and_then(|b| b["Token"].as_str()).ok_or_else(|| anyhow!("Xbox-Anmeldung: unerwartete Antwort."))?.to_string();

    let (st, xsts) = request("POST", "https://xsts.auth.xboxlive.com/xsts/authorize", Body::Json(&json!({
        "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
        "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT"
    })), None)?;
    if !(200..300).contains(&st) {
        let x = xsts.as_ref().and_then(|b| b["XErr"].as_u64()).and_then(xerr_text);
        bail!("{}", x.map(String::from).unwrap_or_else(|| format!("Xbox-Berechtigung fehlgeschlagen (HTTP {st}).")));
    }
    let xsts = xsts.unwrap_or(Value::Null);
    let uhs = xsts["DisplayClaims"]["xui"][0]["uhs"].as_str().ok_or_else(|| anyhow!("Xbox-Berechtigung: unerwartete Antwort."))?;
    let token = xsts["Token"].as_str().unwrap_or("");

    let (st, mc) = request("POST", "https://api.minecraftservices.com/authentication/login_with_xbox",
        Body::Json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{token}") })), None)?;
    if !(200..300).contains(&st) {
        if st == 403 {
            bail!("Minecraft hat diese App-ID abgelehnt (403). Die Azure-App muss von Mojang freigeschaltet sein.");
        }
        bail!("Minecraft-Anmeldung fehlgeschlagen (HTTP {st}).");
    }
    mc.and_then(|b| b["access_token"].as_str().map(String::from)).ok_or_else(|| anyhow!("Minecraft-Anmeldung: unerwartete Antwort."))
}

/// Minecraft-Profil: Name, UUID und aktiver Skin
pub fn fetch_profile(mc_token: &str) -> Result<Profile> {
    let (st, body) = request("GET", "https://api.minecraftservices.com/minecraft/profile", Body::None, Some(mc_token))?;
    if st == 404 { bail!("Auf diesem Konto gibt es kein Minecraft Java Edition."); }
    if !(200..300).contains(&st) {
        bail!("Minecraft-Profil nicht abrufbar (HTTP {st}).");
    }
    let b = body.unwrap_or(Value::Null);
    let skin = b["skins"].as_array().and_then(|s| s.iter().find(|s| s["state"] == "ACTIVE")).map(|s| Skin {
        url: s["url"].as_str().unwrap_or("").into(),
        variant: s["variant"].as_str().unwrap_or("CLASSIC").to_lowercase(),
    });
    Ok(Profile {
        uuid: b["id"].as_str().unwrap_or("").into(), name: b["name"].as_str().unwrap_or("").into(), skin,
        capes: b["capes"].as_array().cloned().unwrap_or_default(),
    })
}

/// Öffentlicher Abruf per UUID (ohne Anmeldung), z. B. für „Skin neu laden“.
pub fn fetch_public_skin(uuid: &str) -> Result<Profile> {
    let (st, body) = request("GET", &format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}"), Body::None, None)?;
    if st == 429 { bail!("Zu viele Anfragen an Mojang. Warte kurz und versuche es noch einmal."); }
    let b = match (st, body) { (200..=299, Some(b)) => b, _ => bail!("Skin nicht abrufbar (HTTP {st}).") };
    let prop = b["properties"].as_array().and_then(|p| p.iter().find(|p| p["name"] == "textures"));
    let tex: Option<Value> = prop.and_then(|p| p["value"].as_str()).and_then(|v| B64.decode(v).ok()).and_then(|v| serde_json::from_slice(&v).ok());
    let skin = tex.as_ref().and_then(|t| t["textures"]["SKIN"].as_object().map(|s| Skin {
        url: s.get("url").and_then(Value::as_str).unwrap_or("").into(),
        variant: if s.get("metadata").and_then(|m| m["model"].as_str()) == Some("slim") { "slim" } else { "classic" }.into(),
    }));
    Ok(Profile { uuid: b["id"].as_str().unwrap_or("").into(), name: b["name"].as_str().unwrap_or("").into(), skin, capes: vec![] })
}

/// Lädt die Skin-PNG – nur von Mojangs Textur-Server.
pub fn download_skin_png(url: &str) -> Result<Vec<u8>> {
    let mut u = url::Url::parse(url).map_err(|_| anyhow!("Unerwartete Skin-Adresse."))?;
    if u.host_str() != Some("textures.minecraft.net") { bail!("Unerwartete Skin-Adresse."); }
    let _ = u.set_scheme("https");
    let res = client().get(u.as_str()).timeout(Duration::from_secs(20)).send()
        .map_err(|e| anyhow!("Skin konnte nicht geladen werden ({}).", crate::util::net_err(&e)))?;
    if !res.status().is_success() { bail!("Skin konnte nicht geladen werden (HTTP {}).", res.status().as_u16()); }
    Ok(res.bytes()?.to_vec())
}

/// Online-Anmeldung für den Spielstart: gespeicherten Refresh-Token einlösen -> Minecraft-Token + Profil.
/// Fehler vom Typ `Expired`: die Anmeldung ist abgelaufen/widerrufen, es muss neu angemeldet werden.
pub fn refresh_session(refresh_token: &str) -> Result<Session> {
    let (st, body) = request("POST", &format!("{TENANT}/token"), Body::Form(&[
        ("grant_type", "refresh_token"), ("client_id", config::MS_CLIENT_ID),
        ("refresh_token", refresh_token), ("scope", SCOPE),
    ]), None)?;
    let tok = body.as_ref().and_then(|b| b["access_token"].as_str()).map(String::from);
    let Some(access) = tok.filter(|_| (200..300).contains(&st)) else {
        let msg = err_desc(&body).unwrap_or_else(|| format!("Microsoft-Anmeldung nicht möglich (HTTP {st})."));
        let code = body.as_ref().and_then(|b| b["error"].as_str()).unwrap_or("");
        if code == "invalid_grant" || code == "interaction_required" { return Err(Expired(msg).into()); }
        bail!("{msg}");
    };
    let mc_token = minecraft_token(&access)?;
    let profile = fetch_profile(&mc_token)?;
    let refresh = body.as_ref().and_then(|b| b["refresh_token"].as_str()).unwrap_or(refresh_token).to_string();
    Ok(Session { mc_token, profile, refresh_token: refresh })
}

// ---------- Anmeldung im Browser (PKCE, lokale Umleitung) ----------
fn esc(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn result_page(ok: bool, text: &str) -> String {
    format!(r#"<!doctype html><html lang="de"><head><meta charset="utf-8"><title>CrafterClient</title>
<style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#0C0F15;color:#ECEEF2;font-family:system-ui,Segoe UI,sans-serif}}
.box{{max-width:440px;padding:36px 40px;border:1px solid rgba(255,255,255,.12);border-radius:16px;background:#1B2029;text-align:center}}
h1{{margin:0 0 12px;font-size:22px;letter-spacing:.06em}}p{{margin:0;color:#C5CBD6;line-height:1.5}}.ok{{color:#5FD08A}}.err{{color:#F08A98}}</style></head>
<body><div class="box"><h1 class="{}">{}</h1><p>{}</p></div></body></html>"#,
        if ok { "ok" } else { "err" }, if ok { "ANGEMELDET" } else { "ANMELDUNG FEHLGESCHLAGEN" }, esc(text))
}

type Query = Vec<(String, String)>;

fn serve_one(mut s: TcpStream, expect_state: &str, tx: &mpsc::Sender<Query>) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while buf.len() < 8192 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match s.read(&mut chunk) { Ok(0) | Err(_) => break, Ok(n) => buf.extend_from_slice(&chunk[..n]) }
    }
    let text = String::from_utf8_lossy(&buf).to_string();
    let target = text.lines().next().and_then(|l| l.split(' ').nth(1)).unwrap_or("/").to_string();
    let reply = |s: &mut TcpStream, code: &str, html: &str| {
        let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{html}", html.len());
    };
    let Ok(u) = url::Url::parse(&format!("http://localhost{target}")) else { reply(&mut s, "400 Bad Request", ""); return };
    if u.path() != "/" { reply(&mut s, "404 Not Found", ""); return; } // z. B. /favicon.ico
    let q: Query = u.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    let get = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    if get("code").is_none() && get("error").is_none() { reply(&mut s, "400 Bad Request", ""); return; }
    let ok_state = get("state").as_deref() == Some(expect_state);
    let ok = get("code").is_some() && ok_state;
    let msg = if ok { "Du kannst dieses Fenster schließen und zum Launcher zurückkehren.".to_string() }
        else if !ok_state { "Die Antwort passt nicht zu dieser Anmeldung. Bitte starte sie im Launcher neu.".into() }
        else { first_line(&get("error_description").or_else(|| get("error")).unwrap_or_else(|| "Unbekannter Fehler.".into())) };
    reply(&mut s, if ok { "200 OK" } else { "400 Bad Request" }, &result_page(ok, &msg));
    if ok_state { let _ = tx.send(q); } // fremde Anfragen ändern nichts an der laufenden Anmeldung
}

pub struct Redirect { pub port: u16, rx: mpsc::Receiver<Query>, stop: Arc<AtomicBool> }
impl Drop for Redirect { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

/// Lokaler Empfänger (nur auf diesem PC erreichbar), IPv4 und – falls möglich – IPv6-Loopback.
pub fn listen_for_redirect(expect_state: &str) -> Result<Redirect> {
    let v4 = TcpListener::bind("127.0.0.1:0")?;
    let port = v4.local_addr()?.port();
    let v6 = TcpListener::bind(format!("[::1]:{port}")).ok();
    v4.set_nonblocking(true)?;
    if let Some(l) = &v6 { let _ = l.set_nonblocking(true); }
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (st, state) = (stop.clone(), expect_state.to_string());
    std::thread::spawn(move || {
        while !st.load(Ordering::Relaxed) {
            for l in std::iter::once(&v4).chain(v6.iter()) {
                if let Ok((s, _)) = l.accept() { let _ = s.set_nonblocking(false); serve_one(s, &state, &tx); }
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
    Ok(Redirect { port, rx, stop })
}

fn random_b64(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    B64URL.encode(b)
}

pub fn pkce_challenge(verifier: &str) -> String { B64URL.encode(Sha256::digest(verifier.as_bytes())) }

fn redirect_error(detail: &str) -> anyhow::Error {
    anyhow!("Microsoft lehnt die Umleitungs-Adresse dieser Anmeldung ab. In der Azure-App ist http://localhost nicht (oder unter der falschen Plattform) \
als Umleitungs-URI eingetragen (Authentifizierung > Plattform hinzufügen > „Mobil- und Desktopanwendungen“ > benutzerdefinierte URI http://localhost). \
\n\nMicrosoft meldet: {detail}")
}

fn is_redirect_err(msg: &str) -> bool {
    let m = msg.to_lowercase();
    ["aadsts90023", "aadsts50011", "aadsts500112", "redirect_uri"].iter().any(|k| m.contains(k))
}

/// Das eigene Anmelde-Fenster (zweiter Prozess, siehe `weblogin`).
struct LoginWindow { child: Option<std::process::Child>, external: bool }

/// Prozess-ID des offenen Anmelde-Fensters, damit es beim Beenden des Launchers mitgeschlossen wird.
static LOGIN_PID: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);

/// Schließt das Anmelde-Fenster samt WebView-Prozessen (beim Beenden des Launchers).
pub fn kill_login_window() {
    let pid = LOGIN_PID.lock().ok().and_then(|mut p| p.take());
    let Some(pid) = pid else { return };
    #[cfg(windows)]
    { let _ = crate::java::quiet(std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"])).status(); }
    #[cfg(not(windows))]
    { let _ = std::process::Command::new("kill").arg(pid.to_string()).status(); }
}
enum WinStatus { Open, Unavailable, Closed }

impl LoginWindow {
    fn open(url: &str) -> Self {
        let child = std::env::current_exe().ok().and_then(|exe| {
            let mut c = std::process::Command::new(exe);
            c.arg("--ms-login").arg(url);
            if let Some(r) = crate::weblogin::LAUNCHER_RECT.lock().ok().and_then(|r| *r) {
                for v in r { c.arg(v.to_string()); }
            }
            crate::java::quiet(&mut c).spawn().ok()
        });
        if let (Some(c), Ok(mut p)) = (child.as_ref(), LOGIN_PID.lock()) { *p = Some(c.id()); }
        if child.is_none() { crate::util::open_url(url); }
        LoginWindow { external: child.is_none(), child }
    }
    fn status(&mut self) -> WinStatus {
        if self.external { return WinStatus::Open; } // Standard-Browser: Ende nicht erkennbar
        match self.child.as_mut().map(|c| c.try_wait()) {
            Some(Ok(Some(st))) if st.code() == Some(crate::weblogin::UNAVAILABLE) => WinStatus::Unavailable,
            Some(Ok(Some(_))) | Some(Err(_)) | None => WinStatus::Closed,
            Some(Ok(None)) => WinStatus::Open,
        }
    }
    fn fallback(&mut self, url: &str) { self.child = None; self.external = true; crate::util::open_url(url); }
    fn close(&mut self) {
        if let Some(c) = self.child.as_mut() { let _ = c.kill(); let _ = c.wait(); }
        self.child = None;
        if let Ok(mut p) = LOGIN_PID.lock() { *p = None; }
    }
}
impl Drop for LoginWindow { fn drop(&mut self) { self.close(); } }

fn browser_auth(on_url: &dyn Fn(&str), cancel: &AtomicBool) -> Result<Value> {
    check_client_id()?;
    let verifier = random_b64(48);
    let state = random_b64(16);
    let rx = listen_for_redirect(&state)?;
    let redirect_uri = format!("http://localhost:{}", rx.port);
    let mut u = url::Url::parse(&format!("{TENANT}/authorize"))?;
    u.query_pairs_mut()
        .append_pair("client_id", config::MS_CLIENT_ID).append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect_uri).append_pair("response_mode", "query")
        .append_pair("scope", SCOPE).append_pair("state", &state)
        .append_pair("code_challenge", &pkce_challenge(&verifier)).append_pair("code_challenge_method", "S256")
        .append_pair("prompt", "select_account");
    on_url(u.as_str());
    let mut win = LoginWindow::open(u.as_str());

    let start = Instant::now();
    let q = loop {
        if cancel.load(Ordering::Relaxed) { return Err(Cancelled.into()); }
        if start.elapsed() > LOGIN_TIMEOUT { bail!("Die Anmeldung hat zu lange gedauert. Bitte starte sie neu."); }
        if let Ok(q) = rx.rx.recv_timeout(Duration::from_millis(200)) { break q; }
        match win.status() {
            WinStatus::Open => {}
            // Fenster nicht möglich (z. B. WebView2 fehlt): Standard-Browser verwenden
            WinStatus::Unavailable => { win.fallback(u.as_str()); }
            // Fenster wurde geschlossen: kurz auf eine schon gesendete Antwort warten, sonst abbrechen
            WinStatus::Closed => match rx.rx.recv_timeout(Duration::from_millis(400)) {
                Ok(q) => break q,
                Err(_) => return Err(Cancelled.into()),
            },
        }
    };
    win.close();
    let get = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    if let Some(e) = get("error") {
        if e == "access_denied" { bail!("Die Anmeldung wurde abgebrochen oder abgelehnt."); }
        let msg = first_line(&get("error_description").unwrap_or(e));
        return Err(if is_redirect_err(&msg) { redirect_error(&msg) } else { anyhow!(msg) });
    }
    let code = get("code").unwrap_or_default();
    let (st, body) = request("POST", &format!("{TENANT}/token"), Body::Form(&[
        ("grant_type", "authorization_code"), ("client_id", config::MS_CLIENT_ID), ("code", &code),
        ("redirect_uri", &redirect_uri), ("code_verifier", &verifier), ("scope", SCOPE),
    ]), None)?;
    match body {
        Some(b) if (200..300).contains(&st) && b["access_token"].is_string() => Ok(b),
        other => {
            let msg = err_desc(&other).unwrap_or_else(|| format!("Microsoft-Anmeldung nicht möglich (HTTP {st})."));
            Err(if is_redirect_err(&msg) { redirect_error(&msg) } else { anyhow!(msg) })
        }
    }
}

/// Kompletter Login. `on_url`: Adresse der Anmeldeseite (falls sich der Browser nicht öffnet),
/// `on_code`: Gerätecode + Adresse zum Anzeigen.
pub fn login(method: Method, cancel: &AtomicBool, on_url: &dyn Fn(&str), on_code: &dyn Fn(&str, &str)) -> Result<LoginResult> {
    let tok = match method {
        Method::Code => {
            let dc = start_device_code()?;
            on_code(&dc.user_code, &dc.verification_uri);
            crate::util::open_url(&dc.verification_uri);
            poll_token(&dc, cancel)?
        }
        Method::Browser => browser_auth(on_url, cancel)?,
    };
    let mc = minecraft_token(tok["access_token"].as_str().unwrap_or(""))?;
    let profile = fetch_profile(&mc)?;
    Ok(LoginResult { profile, refresh_token: tok["refresh_token"].as_str().map(String::from) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_example() {
        // Beispiel aus RFC 7636, Anhang B
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn redirect_listener_roundtrip() {
        let r = listen_for_redirect("abc").unwrap();
        let get = |path: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", r.port)).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        assert!(get("/favicon.ico").starts_with("HTTP/1.1 404"));
        assert!(get("/?code=x&state=falsch").contains("passt nicht zu dieser Anmeldung")); // fremde Antwort
        assert!(r.rx.try_recv().is_err()); // ... ändert nichts
        let ok = get("/?code=XYZ&state=abc");
        assert!(ok.starts_with("HTTP/1.1 200") && ok.contains("ANGEMELDET"));
        let q = r.rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(q.contains(&("code".to_string(), "XYZ".to_string())));
    }

    #[test]
    fn html_is_escaped() {
        assert!(result_page(false, "<script>").contains("&lt;script&gt;"));
    }
}
