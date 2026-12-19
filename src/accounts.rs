//! Mehrere Microsoft-Konten (entspricht src/launcher/accounts.js, gleiches account.json).
//! Gespeichert werden nur Name, UUID und Armstil (keine Zugangsdaten) sowie der zuletzt geladene Skin als Bild.
use crate::msauth::{self, Profile};
use anyhow::{bail, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

fn valid_uuid(u: &str) -> bool { Regex::new(r"^[0-9a-fA-F-]{32,36}$").unwrap().is_match(u) }

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Account { pub uuid: String, pub name: String, pub model: String }

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Data { pub active: Option<String>, pub accounts: Vec<Account> }

impl Data {
    pub fn active_account(&self) -> Option<&Account> {
        self.accounts.iter().find(|a| Some(&a.uuid) == self.active.as_ref())
    }
}

#[derive(Clone)]
pub struct AccountStore { file: PathBuf, skin_dir: PathBuf }

fn model_ok(m: &str) -> bool { m == "classic" || m == "slim" }

impl AccountStore {
    pub fn new(file: PathBuf, skin_dir: PathBuf) -> Self { Self { file, skin_dir } }

    pub fn read(&self) -> Data {
        let d: Value = fs::read(&self.file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        // Altes Format mit nur einem Konto ({ uuid, name }) wird übernommen
        let list: Vec<Value> = match d.get("accounts").and_then(Value::as_array) {
            Some(l) => l.clone(),
            None if d["uuid"].is_string() && d["name"].is_string() => vec![d.clone()],
            None => vec![],
        };
        let mut accounts: Vec<Account> = vec![];
        for a in list {
            let (Some(uuid), Some(name)) = (a["uuid"].as_str(), a["name"].as_str()) else { continue };
            if !valid_uuid(uuid) || accounts.iter().any(|x| x.uuid == uuid) { continue; }
            let model = a["model"].as_str().filter(|m| model_ok(m)).unwrap_or("classic");
            accounts.push(Account { uuid: uuid.into(), name: name.chars().take(16).collect(), model: model.into() });
        }
        let wanted = d["active"].as_str().or_else(|| d["uuid"].as_str());
        let active = accounts.iter().find(|a| Some(a.uuid.as_str()) == wanted).or(accounts.first()).map(|a| a.uuid.clone());
        Data { active, accounts }
    }

    fn write(&self, d: &Data) -> Result<()> {
        if d.accounts.is_empty() { let _ = fs::remove_file(&self.file); return Ok(()); }
        if let Some(p) = self.file.parent() { fs::create_dir_all(p)?; }
        fs::write(&self.file, serde_json::to_vec_pretty(d)?)?;
        Ok(())
    }

    /// Konto hinzufügen oder aktualisieren (gleiche UUID) und aktiv setzen
    pub fn upsert(&self, uuid: &str, name: &str, model: Option<&str>) -> Result<Account> {
        if !valid_uuid(uuid) || name.is_empty() { bail!("Ungültiges Konto."); }
        let mut d = self.read();
        let old = d.accounts.iter().position(|a| a.uuid == uuid);
        let model = model.filter(|m| model_ok(m)).map(String::from)
            .unwrap_or_else(|| old.map(|i| d.accounts[i].model.clone()).unwrap_or_else(|| "classic".into()));
        let entry = Account { uuid: uuid.into(), name: name.chars().take(16).collect(), model };
        match old { Some(i) => d.accounts[i] = entry.clone(), None => d.accounts.push(entry.clone()) }
        d.active = Some(uuid.into());
        self.write(&d)?;
        Ok(entry)
    }

    pub fn set_active(&self, uuid: &str) -> Result<Account> {
        let mut d = self.read();
        let Some(acc) = d.accounts.iter().find(|a| a.uuid == uuid).cloned() else { bail!("Dieses Konto gibt es nicht (mehr).") };
        d.active = Some(uuid.into());
        self.write(&d)?;
        Ok(acc)
    }

    pub fn update(&self, uuid: &str, name: Option<&str>, model: Option<&str>) {
        let mut d = self.read();
        let Some(a) = d.accounts.iter_mut().find(|a| a.uuid == uuid) else { return };
        if let Some(n) = name.filter(|n| !n.is_empty()) { a.name = n.chars().take(16).collect(); }
        if let Some(m) = model.filter(|m| model_ok(m)) { a.model = m.into(); }
        let _ = self.write(&d);
    }

    /// Entfernt ein Konto. War es aktiv, wird das erste übrige aktiv. Gibt das neue aktive Konto zurück.
    pub fn remove(&self, uuid: &str) -> Option<Account> {
        let mut d = self.read();
        if d.accounts.iter().any(|a| a.uuid == uuid) {
            d.accounts.retain(|a| a.uuid != uuid);
            if d.active.as_deref() == Some(uuid) { d.active = d.accounts.first().map(|a| a.uuid.clone()); }
            let _ = self.write(&d);
            self.forget_skin(uuid);
        }
        self.read().active_account().cloned()
    }

    // ---------- gespeicherter Skin pro Konto ----------
    fn skin_file(&self, uuid: &str) -> Option<PathBuf> {
        valid_uuid(uuid).then(|| self.skin_dir.join(format!("{uuid}.png")))
    }
    pub fn cache_skin(&self, uuid: &str, png: &[u8]) {
        if let Some(f) = self.skin_file(uuid) { let _ = fs::create_dir_all(&self.skin_dir); let _ = fs::write(f, png); }
    }
    pub fn forget_skin(&self, uuid: &str) { if let Some(f) = self.skin_file(uuid) { let _ = fs::remove_file(f); } }
    pub fn read_skin(&self, uuid: &str) -> Option<Vec<u8>> { fs::read(self.skin_file(uuid)?).ok() }

    /// Lädt den aktuellen Skin eines Kontos und merkt ihn beim Konto (Konto-Menü, Offline-Wechsel).
    /// Gibt die PNG zurück (oder `None`, wenn das Konto keinen eigenen Skin hat).
    pub fn sync_skin(&self, p: &Profile) -> Result<Option<Vec<u8>>> {
        let Some(skin) = &p.skin else { self.forget_skin(&p.uuid); return Ok(None) };
        let png = msauth::download_skin_png(&skin.url)?;
        self.cache_skin(&p.uuid, &png);
        self.update(&p.uuid, None, Some(&skin.variant));
        Ok(Some(png))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "069a79f444e94726a5befca90e38aaf5";
    const B: &str = "853c80ef3c3749fdaa49938b674adae6";

    #[test]
    fn accounts_roundtrip_and_legacy() {
        let dir = std::env::temp_dir().join(format!("cl-acc-{}", rand::random::<u32>()));
        let st = AccountStore::new(dir.join("account.json"), dir.join("skins"));
        // altes Format
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("account.json"), format!(r#"{{"uuid":"{A}","name":"Notch"}}"#)).unwrap();
        let d = st.read();
        assert_eq!(d.active.as_deref(), Some(A));
        assert_eq!(d.accounts[0].model, "classic");
        // zweites Konto wird aktiv, Entfernen gibt das erste zurück
        st.upsert(B, "jeb_", Some("slim")).unwrap();
        assert_eq!(st.read().active.as_deref(), Some(B));
        assert_eq!(st.remove(B).unwrap().uuid, A);
        assert!(st.upsert("nicht-gueltig!", "x", None).is_err());
        st.cache_skin(A, b"png");
        assert_eq!(st.read_skin(A).unwrap(), b"png");
        st.remove(A);
        assert!(st.read().accounts.is_empty() && st.read_skin(A).is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
