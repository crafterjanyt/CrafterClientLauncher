//! Speichert pro Konto den Microsoft-Refresh-Token (entspricht src/launcher/tokens.js).
//! Der Token wird mit der Windows-Kontoverschlüsselung (DPAPI) abgelegt und ist nur für diesen Windows-Benutzer
//! lesbar. Ist keine Verschlüsselung verfügbar (nicht Windows), wird NICHTS gespeichert.
//! Datei: account-tokens-rs.json (das Format der Electron-Version ist nicht kompatibel, dort ist neu anmelden nötig).
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use regex::Regex;
use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

#[derive(Clone)]
pub struct TokenVault { file: PathBuf }

fn valid_uuid(u: &str) -> bool { Regex::new(r"^[0-9a-fA-F-]{32,36}$").unwrap().is_match(u) }

#[cfg(windows)]
mod os {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

    fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
            let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
            let ok = if protect {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
            };
            if ok == 0 || out.pbData.is_null() { return None; }
            let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData as _);
            Some(v)
        }
    }
    pub fn available() -> bool { true }
    pub fn protect(d: &[u8]) -> Option<Vec<u8>> { run(d, true) }
    pub fn unprotect(d: &[u8]) -> Option<Vec<u8>> { run(d, false) }
}

#[cfg(not(windows))]
mod os {
    pub fn available() -> bool { false }
    pub fn protect(_: &[u8]) -> Option<Vec<u8>> { None }
    pub fn unprotect(_: &[u8]) -> Option<Vec<u8>> { None }
}

impl TokenVault {
    pub fn new(file: PathBuf) -> Self { Self { file } }
    pub fn available(&self) -> bool { os::available() }

    fn read(&self) -> Map<String, Value> {
        fs::read(&self.file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }
    fn write(&self, d: &Map<String, Value>) {
        if d.is_empty() { let _ = fs::remove_file(&self.file); return; }
        if let Some(p) = self.file.parent() { let _ = fs::create_dir_all(p); }
        let _ = fs::write(&self.file, serde_json::to_vec(d).unwrap_or_default());
    }

    pub fn has(&self, uuid: &str) -> bool { valid_uuid(uuid) && self.read().get(uuid).map(Value::is_string).unwrap_or(false) }

    pub fn get(&self, uuid: &str) -> Option<String> {
        if !self.has(uuid) || !self.available() { return None; }
        let blob = B64.decode(self.read().get(uuid)?.as_str()?).ok()?;
        String::from_utf8(os::unprotect(&blob)?).ok()
    }

    /// `false`, wenn nichts gespeichert werden konnte
    pub fn set(&self, uuid: &str, token: &str) -> bool {
        if !valid_uuid(uuid) || token.is_empty() { return false; }
        let Some(blob) = os::protect(token.as_bytes()) else { return false };
        let mut d = self.read();
        d.insert(uuid.into(), Value::String(B64.encode(blob)));
        self.write(&d);
        true
    }

    pub fn delete(&self, uuid: &str) {
        let mut d = self.read();
        if d.remove(uuid).is_some() { self.write(&d); }
    }
}
