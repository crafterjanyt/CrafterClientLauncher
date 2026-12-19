//! Fabric-Profil (entspricht src/launcher/fabric.js).
use crate::util::{fetch_json, read_json_safe, write_json, HttpStatus};
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::path::Path;

const META: &str = "https://meta.fabricmc.net/v2/versions/loader";

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn get_profile(game_dir: &Path, mc: &str) -> Result<Value> {
    let cache = game_dir.join("versions").join(format!("fabric-profile-{mc}.json"));
    let online = (|| -> Result<Value> {
        let loaders = match fetch_json(&format!("{META}/{}", enc(mc))) {
            Ok(v) => v,
            Err(e) => match e.downcast_ref::<HttpStatus>() {
                Some(HttpStatus(400 | 404, _)) => Value::Array(vec![]),
                _ => return Err(e),
            },
        };
        let list = loaders.as_array().filter(|l| !l.is_empty())
            .ok_or_else(|| anyhow!("Fabric unterstützt Minecraft {mc} (noch) nicht."))?;
        let pick = list.iter().find(|l| l["loader"]["stable"] == true).unwrap_or(&list[0]);
        let ver = pick["loader"]["version"].as_str().unwrap_or("");
        let profile = fetch_json(&format!("{META}/{}/{}/profile/json", enc(mc), enc(ver)))?;
        write_json(&cache, &profile)?;
        Ok(profile)
    })();
    match online {
        Ok(p) => Ok(p),
        Err(e) => read_json_safe(&cache).ok_or(e),
    }
}
