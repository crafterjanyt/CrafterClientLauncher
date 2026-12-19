//! Mojang-Capes eines Kontos: Liste + Texturen im Cache (Skin-Bearbeiten-Fenster, 3D-Figur).
//! Die Liste kommt aus dem Minecraft-Profil (`capes`), aktiv ist die mit Status ACTIVE.
use crate::msauth::{download_skin_png, Profile};
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CapeInfo { pub id: String, pub alias: String, pub active: bool }

#[derive(Clone)]
pub struct CapeStore { dir: PathBuf }

fn valid(s: &str) -> bool { Regex::new(r"^[0-9a-fA-F-]{8,40}$").unwrap().is_match(s) }

impl CapeStore {
    pub fn new(dir: PathBuf) -> Self { Self { dir } }
    fn list_file(&self, uuid: &str) -> PathBuf { self.dir.join(format!("{uuid}.json")) }
    fn png_file(&self, uuid: &str, id: &str) -> PathBuf { self.dir.join(format!("{uuid}-{id}.png")) }

    pub fn list(&self, uuid: &str) -> Vec<CapeInfo> {
        if !valid(uuid) { return vec![]; }
        fs::read(self.list_file(uuid)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn png(&self, uuid: &str, id: &str) -> Option<Vec<u8>> {
        if !valid(uuid) || !valid(id) { return None; }
        fs::read(self.png_file(uuid, id)).ok()
    }
    /// PNG der aktiven Cape (oder `None`)
    pub fn active_png(&self, uuid: &str) -> Option<Vec<u8>> {
        let a = self.list(uuid).into_iter().find(|c| c.active)?;
        self.png(uuid, &a.id)
    }

    /// Markiert eine Cape als aktiv (oder keine) – nach erfolgreicher Änderung bei Mojang
    pub fn set_active_local(&self, uuid: &str, id: Option<&str>) {
        let mut l = self.list(uuid);
        for c in &mut l { c.active = Some(c.id.as_str()) == id; }
        let _ = self.write_list(uuid, &l);
    }

    fn write_list(&self, uuid: &str, l: &[CapeInfo]) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.list_file(uuid), serde_json::to_vec(l)?)?;
        Ok(())
    }

    /// Liste und Texturen aus dem Profil übernehmen (lädt fehlende PNGs von Mojangs Textur-Server)
    pub fn save_from_profile(&self, p: &Profile) -> Result<()> {
        if !valid(&p.uuid) { return Ok(()); }
        fs::create_dir_all(&self.dir)?;
        let mut list = vec![];
        for c in &p.capes {
            let (Some(id), Some(url)) = (c["id"].as_str(), c["url"].as_str()) else { continue };
            if !valid(id) { continue; }
            if !self.png_file(&p.uuid, id).exists() {
                match download_skin_png(url) { Ok(b) => { let _ = fs::write(self.png_file(&p.uuid, id), b); } Err(_) => continue }
            }
            list.push(CapeInfo { id: id.into(), alias: c["alias"].as_str().unwrap_or("Cape").into(), active: c["state"] == "ACTIVE" });
        }
        // nicht mehr vorhandene Texturen aufräumen
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if let Some(rest) = n.strip_prefix(&format!("{}-", p.uuid)) {
                    if let Some(id) = rest.strip_suffix(".png") { if !list.iter().any(|c| c.id == id) { let _ = fs::remove_file(e.path()); } }
                }
            }
        }
        self.write_list(&p.uuid, &list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn list_and_active_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cl-cape-{}", rand::random::<u32>()));
        let st = CapeStore::new(dir.clone());
        let uuid = "069a79f444e94726a5befca90e38aaf5";
        let p = Profile { uuid: uuid.into(), name: "x".into(), skin: None, capes: vec![
            json!({"id":"aaaa1111-0000-0000-0000-000000000001","alias":"Migrator","state":"ACTIVE","url":"https://example.com/x"}),
        ] };
        // PNG liegt schon im Cache, es wird nichts geladen
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{uuid}-aaaa1111-0000-0000-0000-000000000001.png")), b"png").unwrap();
        st.save_from_profile(&p).unwrap();
        assert_eq!(st.list(uuid), vec![CapeInfo { id: "aaaa1111-0000-0000-0000-000000000001".into(), alias: "Migrator".into(), active: true }]);
        assert_eq!(st.active_png(uuid).unwrap(), b"png");
        st.set_active_local(uuid, None);
        assert!(st.active_png(uuid).is_none());
        assert!(st.list("../etc").is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
