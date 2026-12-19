//! Kleiner lokaler Yggdrasil-Server (nur 127.0.0.1), entspricht skinserver.js.
//! authlib-injector leitet die Skin-Abfragen des Spiels hierher, so erscheint der gewählte Skin in JEDER Instanz –
//! mit oder ohne CrafterClient. Es werden weder Tokens noch Passwörter verarbeitet; er liefert nur den gewählten Skin aus.
use crate::skinstore::{sha256_hex, SkinStore};
use anyhow::Result;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use regex::Regex;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use rsa::signature::{SignatureEncoding, Signer};
use rsa::RsaPrivateKey;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Inner {
    store: SkinStore,
    version: String,
    port: u16,
    player: Mutex<Option<(String, String)>>, // (Name, UUID ohne Bindestriche)
    textures: Mutex<HashMap<String, Vec<u8>>>, // sha256 -> PNG
    public_pem: String,
    key: SigningKey<sha1::Sha1>,
}

#[derive(Clone)]
pub struct SkinServer { inner: Arc<Inner> }

/// Schlüssel einmal erzeugen und im Spielordner merken (die Erzeugung dauert einige Sekunden).
fn load_or_create_key(file: &Path) -> Result<RsaPrivateKey> {
    if let Ok(pem) = std::fs::read_to_string(file) {
        if let Ok(k) = RsaPrivateKey::from_pkcs8_pem(&pem) { return Ok(k); }
    }
    let k = RsaPrivateKey::new(&mut rand::thread_rng(), 2048)?;
    if let Some(p) = file.parent() { let _ = std::fs::create_dir_all(p); }
    let _ = std::fs::write(file, k.to_pkcs8_pem(LineEnding::LF)?.as_bytes());
    Ok(k)
}

impl SkinServer {
    /// Startet den Server auf einem freien lokalen Port.
    pub fn start(store: SkinStore, version: &str, key_file: &Path) -> Result<Self> {
        let key = load_or_create_key(key_file)?;
        let public_pem = key.to_public_key().to_public_key_pem(LineEnding::LF)?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let inner = Arc::new(Inner {
            store, version: version.into(), port, player: Mutex::new(None), textures: Mutex::new(HashMap::new()),
            public_pem, key: SigningKey::<sha1::Sha1>::new(key),
        });
        let i2 = inner.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let i = i2.clone();
                std::thread::spawn(move || i.handle(s));
            }
        });
        Ok(Self { inner })
    }

    pub fn api_root(&self) -> String { format!("http://127.0.0.1:{}", self.inner.port) }

    pub fn set_player(&self, name: &str, uuid: &str) { *self.inner.player.lock().unwrap() = Some((name.into(), uuid.into())); }
}

fn respond(s: &mut TcpStream, code: &str, ctype: &str, body: &[u8], extra: &str) {
    let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n", body.len());
    let _ = s.write_all(body);
}
fn json_resp(s: &mut TcpStream, code: &str, v: &Value) { respond(s, code, "application/json; charset=utf-8", v.to_string().as_bytes(), ""); }

impl Inner {
    fn handle(&self, mut s: TcpStream) {
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = vec![];
        let mut chunk = [0u8; 2048];
        // Kopf lesen
        while buf.len() < 16384 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            match s.read(&mut chunk) { Ok(0) | Err(_) => break, Ok(n) => buf.extend_from_slice(&chunk[..n]) }
        }
        let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(buf.len());
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let mut first = head.lines().next().unwrap_or("").split(' ');
        let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
        let path = target.split('?').next().unwrap_or("/");
        let clen: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
        let mut body: Vec<u8> = buf[head_end.min(buf.len())..].to_vec();
        while body.len() < clen.min(65536) {
            match s.read(&mut chunk) { Ok(0) | Err(_) => break, Ok(n) => body.extend_from_slice(&chunk[..n]) }
        }

        if method == "GET" && (path == "/" || path.is_empty()) {
            return json_resp(&mut s, "200 OK", &json!({
                "meta": { "serverName": "CrafterLauncher", "implementationName": "crafter-launcher", "implementationVersion": self.version },
                "skinDomains": ["127.0.0.1"], "signaturePublickey": self.public_pem
            }));
        }
        if method == "GET" {
            if let Some(c) = Regex::new(r"^/sessionserver/session/minecraft/profile/([0-9a-fA-F-]{32,36})$").unwrap().captures(path) {
                let uuid = c[1].replace('-', "").to_lowercase();
                let me = self.player.lock().unwrap().clone();
                return match me {
                    Some((name, id)) if id == uuid => json_resp(&mut s, "200 OK", &self.profile(&uuid, &name)),
                    _ => respond(&mut s, "204 No Content", "text/plain", b"", ""),
                };
            }
            if let Some(c) = Regex::new(r"^/textures/([0-9a-f]{64})\.png$").unwrap().captures(path) {
                let tex = self.textures.lock().unwrap().get(&c[1]).cloned();
                return match tex {
                    Some(b) => respond(&mut s, "200 OK", "image/png", &b, "Cache-Control: max-age=3600\r\n"),
                    None => respond(&mut s, "404 Not Found", "text/plain", b"", ""),
                };
            }
        }
        // Namens-Abfrage (z. B. für Befehle): wir kennen nur den eigenen Spieler.
        if method == "POST" && path == "/api/profiles/minecraft" {
            let names: Vec<String> = serde_json::from_slice::<Value>(&body).ok().and_then(|v| v.as_array().cloned())
                .map(|a| a.iter().map(|n| n.as_str().unwrap_or("").to_lowercase()).collect()).unwrap_or_default();
            let me = self.player.lock().unwrap().clone();
            let out = match me { Some((n, id)) if names.contains(&n.to_lowercase()) => json!([{ "id": id, "name": n }]), _ => json!([]) };
            return json_resp(&mut s, "200 OK", &out);
        }
        json_resp(&mut s, "404 Not Found", &json!({ "error": "NotFound" }));
    }

    fn profile(&self, uuid: &str, name: &str) -> Value {
        let mut props = vec![];
        if let Some(sel) = self.store.get_selected() {
            let hash = sha256_hex(&sel.bytes);
            self.textures.lock().unwrap().insert(hash.clone(), sel.bytes);
            let mut skin = json!({ "url": format!("http://127.0.0.1:{}/textures/{hash}.png", self.port) });
            if sel.model == "slim" { skin["metadata"] = json!({ "model": "slim" }); }
            let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
            let value = B64.encode(json!({ "timestamp": ts, "profileId": uuid, "profileName": name, "textures": { "SKIN": skin } }).to_string());
            let sig = B64.encode(self.key.sign(value.as_bytes()).to_bytes());
            props.push(json!({ "name": "textures", "value": value, "signature": sig }));
        }
        json!({ "id": uuid, "name": name, "properties": props })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;

    fn get(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut out = vec![];
        s.read_to_end(&mut out).unwrap();
        let p = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (String::from_utf8_lossy(&out[..p]).lines().next().unwrap().to_string(), out[p..].to_vec())
    }

    #[test]
    fn serves_signed_profile_and_texture() {
        let dir = std::env::temp_dir().join(format!("cl-srv-{}", rand::random::<u32>()));
        let store = SkinStore::new(dir.join("skins"));
        let mut png = vec![0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend_from_slice(&64u32.to_be_bytes()); png.extend_from_slice(&64u32.to_be_bytes()); png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        store.add("Test", "slim", "manual", &png, true).unwrap();
        let srv = SkinServer::start(store, "0.7.0", &dir.join("key.pem")).unwrap();
        srv.set_player("Player", "a01e3843e5213998958af459800e4d11");
        let port: u16 = srv.api_root().rsplit(':').next().unwrap().parse().unwrap();

        let (st, body) = get(port, "/");
        assert!(st.contains("200"));
        let meta: Value = serde_json::from_slice(&body).unwrap();
        let pubkey = rsa::RsaPublicKey::from_public_key_pem(meta["signaturePublickey"].as_str().unwrap()).unwrap();

        let (st, body) = get(port, "/sessionserver/session/minecraft/profile/a01e3843-e521-3998-958a-f459800e4d11");
        assert!(st.contains("200"), "{st}");
        let prof: Value = serde_json::from_slice(&body).unwrap();
        let prop = &prof["properties"][0];
        // Signatur prüfen (RSA-SHA1 über den Base64-Text, wie Minecraft es tut)
        let sig = Signature::try_from(B64.decode(prop["signature"].as_str().unwrap()).unwrap().as_slice()).unwrap();
        VerifyingKey::<sha1::Sha1>::new(pubkey).verify(prop["value"].as_str().unwrap().as_bytes(), &sig).unwrap();
        let tex: Value = serde_json::from_slice(&B64.decode(prop["value"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(tex["textures"]["SKIN"]["metadata"]["model"], "slim");
        let url = tex["textures"]["SKIN"]["url"].as_str().unwrap().to_string();
        let (st, img) = get(port, url.split(&format!(":{port}")).nth(1).unwrap());
        assert!(st.contains("200") && img == png);
        // Fremde UUID -> 204
        assert!(get(port, "/sessionserver/session/minecraft/profile/00000000000000000000000000000000").0.contains("204"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
