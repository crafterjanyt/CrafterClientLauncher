//! Instanzen und Gruppen (entspricht src/launcher/instances.js, gleiches instances.json).
use anyhow::{anyhow, bail, Result};
use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mc_version: String,
    #[serde(default = "fabric")]
    pub loader: String,
    #[serde(default = "yes")]
    pub crafter_client: bool,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub created: u64,
    #[serde(default)]
    pub last_played: u64,
    #[serde(default)]
    pub playtime_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
fn fabric() -> String { "fabric".into() }
fn yes() -> bool { true }

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Data {
    pub selected: Option<String>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub list: Vec<Instance>,
}

pub struct InstanceStore {
    file: PathBuf,
    root: PathBuf,
    pub data: Data,
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 32 {
        bail!("Der Name muss 1–32 Zeichen lang sein.");
    }
    Ok(n.to_string())
}

fn hex_id(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::thread_rng().fill(&mut b[..]);
    hex::encode(b)
}

impl InstanceStore {
    pub fn new(file: PathBuf, root: PathBuf, default_mc: &str) -> Self {
        let data = Self::load(&file, default_mc);
        let s = Self { file, root, data };
        let _ = s.save();
        s
    }

    fn load(file: &Path, default_mc: &str) -> Data {
        if let Some(mut d) = fs::read(file).ok().and_then(|b| serde_json::from_slice::<Data>(&b).ok()) {
            let ids: Vec<String> = d.groups.iter().map(|g| g.id.clone()).collect();
            for i in &mut d.list {
                if i.group.as_ref().map(|g| !ids.contains(g)).unwrap_or(false) {
                    i.group = None;
                }
            }
            return d;
        }
        Data {
            selected: Some("crafterclient".into()),
            groups: vec![],
            list: vec![Instance {
                id: "crafterclient".into(), name: "CrafterClient".into(), mc_version: default_mc.into(),
                loader: "fabric".into(), crafter_client: true, builtin: true, created: now_ms(),
                last_played: 0, playtime_ms: 0, group: None, extra: Map::new(),
            }],
        }
    }

    fn save(&self) -> Result<()> {
        fs::create_dir_all(self.file.parent().unwrap())?;
        fs::write(&self.file, serde_json::to_vec_pretty(&self.data)?)?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Instance> { self.data.list.iter().find(|i| i.id == id) }
    fn get_mut(&mut self, id: &str) -> Result<&mut Instance> {
        self.data.list.iter_mut().find(|i| i.id == id).ok_or_else(|| anyhow!("Unbekannte Instanz."))
    }

    /// Ordner einer Instanz; Fehler, wenn die ID unbekannt oder unsicher ist.
    pub fn dir(&self, id: &str) -> Result<PathBuf> {
        if !Regex::new(r"^[a-z0-9-]+$").unwrap().is_match(id) || self.get(id).is_none() {
            bail!("Unbekannte Instanz.");
        }
        Ok(self.root.join(id))
    }

    pub fn create(&mut self, name: &str, mc_version: &str, crafter_client: bool) -> Result<Instance> {
        let name = check_name(name)?;
        if !Regex::new(r"^[0-9A-Za-z._-]{1,32}$").unwrap().is_match(mc_version) {
            bail!("Ungültige Minecraft-Version.");
        }
        let slug = Regex::new(r"[^a-z0-9]+").unwrap().replace_all(&name.to_lowercase(), "-").trim_matches('-').to_string();
        let slug = if slug.is_empty() { "instanz".to_string() } else { slug };
        let id = loop {
            let id = format!("{slug}-{}", hex_id(2));
            if self.get(&id).is_none() { break id; }
        };
        let inst = Instance {
            id: id.clone(), name, mc_version: mc_version.into(), loader: "fabric".into(), crafter_client,
            builtin: false, created: now_ms(), last_played: 0, playtime_ms: 0, group: None, extra: Map::new(),
        };
        self.data.list.push(inst.clone());
        if self.data.selected.is_none() { self.data.selected = Some(id); }
        self.save()?;
        Ok(inst)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let name = check_name(name)?;
        self.get_mut(id)?.name = name;
        self.save()
    }

    fn group_name(name: &str) -> Result<String> {
        let n = name.trim();
        if n.is_empty() || n.chars().count() > 32 { bail!("Der Gruppenname muss 1–32 Zeichen lang sein."); }
        Ok(n.to_string())
    }

    pub fn create_group(&mut self, name: &str, instance_ids: &[String]) -> Result<Group> {
        let name = Self::group_name(name)?;
        if self.data.groups.iter().any(|g| g.name.to_lowercase() == name.to_lowercase()) {
            bail!("Eine Gruppe mit diesem Namen gibt es schon.");
        }
        if instance_ids.iter().any(|i| self.get(i).is_none()) { bail!("Unbekannte Instanz."); }
        let id = loop {
            let id = format!("g-{}", hex_id(3));
            if !self.data.groups.iter().any(|g| g.id == id) { break id; }
        };
        let group = Group { id: id.clone(), name };
        self.data.groups.push(group.clone());
        for i in &mut self.data.list {
            if instance_ids.contains(&i.id) { i.group = Some(id.clone()); }
        }
        self.save()?;
        Ok(group)
    }

    pub fn rename_group(&mut self, id: &str, name: &str) -> Result<()> {
        let name = Self::group_name(name)?;
        if !self.data.groups.iter().any(|g| g.id == id) { bail!("Diese Gruppe gibt es nicht (mehr)."); }
        if self.data.groups.iter().any(|g| g.id != id && g.name.to_lowercase() == name.to_lowercase()) {
            bail!("Eine Gruppe mit diesem Namen gibt es schon.");
        }
        self.data.groups.iter_mut().find(|g| g.id == id).unwrap().name = name;
        self.save()
    }

    /// Löscht nur die Gruppe, die Instanzen darin bleiben erhalten.
    pub fn delete_group(&mut self, id: &str) -> Result<()> {
        if !self.data.groups.iter().any(|g| g.id == id) { bail!("Diese Gruppe gibt es nicht (mehr)."); }
        self.data.groups.retain(|g| g.id != id);
        for i in &mut self.data.list { if i.group.as_deref() == Some(id) { i.group = None; } }
        self.save()
    }

    pub fn set_group(&mut self, instance_id: &str, group_id: Option<&str>) -> Result<()> {
        if let Some(g) = group_id {
            if !self.data.groups.iter().any(|x| x.id == g) { bail!("Diese Gruppe gibt es nicht (mehr)."); }
        }
        self.get_mut(instance_id)?.group = group_id.map(String::from);
        self.save()
    }

    pub fn select(&mut self, id: &str) -> Result<()> {
        self.get_mut(id)?;
        self.data.selected = Some(id.into());
        self.save()
    }

    pub fn touch(&mut self, id: &str) {
        if let Ok(i) = self.get_mut(id) { i.last_played = now_ms(); let _ = self.save(); }
    }

    pub fn add_playtime(&mut self, id: &str, ms: u64) {
        if ms == 0 { return; }
        if let Ok(i) = self.get_mut(id) { i.playtime_ms += ms; let _ = self.save(); }
    }

    /// Löscht die Instanz samt Ordner (Welten, Mods, Einstellungen).
    pub fn remove(&mut self, id: &str) -> Result<()> {
        let folder = self.dir(id)?;
        if !folder.starts_with(&self.root) { bail!("Ungültiger Pfad."); }
        let _ = fs::remove_dir_all(&folder);
        self.data.list.retain(|i| i.id != id);
        if self.data.selected.as_deref() == Some(id) {
            self.data.selected = self.data.list.first().map(|i| i.id.clone());
        }
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_compat() {
        let dir = std::env::temp_dir().join(format!("cl-test-{}", hex_id(4)));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("instances.json");
        // Datei im Format der Electron-Version (inkl. unbekanntem Feld)
        fs::write(&file, r#"{"selected":"a-1","groups":[{"id":"g-1","name":"X"}],"list":[
          {"id":"a-1","name":"A","mcVersion":"26.3","loader":"fabric","crafterClient":false,"builtin":false,
           "created":1,"lastPlayed":2,"playtimeMs":3,"group":"g-1","zukunft":42},
          {"id":"b-2","name":"B","mcVersion":"1.21","group":"geloescht"}]}"#).unwrap();
        let mut s = InstanceStore::new(file.clone(), dir.join("instances"), "26.3");
        assert_eq!(s.get("a-1").unwrap().playtime_ms, 3);
        assert!(s.get("b-2").unwrap().group.is_none()); // Verweis auf gelöschte Gruppe entfernt
        let i = s.create("Mein Test!", "26.3", true).unwrap();
        assert!(i.id.starts_with("mein-test-"));
        assert!(s.create("", "26.3", true).is_err());
        s.remove(&i.id).unwrap();
        let saved = fs::read_to_string(&file).unwrap();
        assert!(saved.contains("\"zukunft\": 42")); // unbekannte Felder bleiben erhalten
        let _ = fs::remove_dir_all(dir);
    }
}
