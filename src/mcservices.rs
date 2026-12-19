//! Minecraft-Services-API: Skin zum Konto hochladen (entspricht den Skin-Teilen von mcservices.js).
//! Dann sehen ihn ALLE Spieler auf Servern (auch ohne CrafterClient). Der Zugangsschlüssel kommt aus
//! `msauth::refresh_session` und wird nie gespeichert.
use crate::util::client;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://api.minecraftservices.com/minecraft/profile";

fn explain(status: u16, body: &Option<Value>) -> String {
    match status {
        401 => "Die Anmeldung bei Mojang ist abgelaufen. Melde dich im Konto-Menü neu an.".into(),
        429 => "Zu viele Anfragen an Mojang. Warte kurz und versuche es noch einmal.".into(),
        403 => "Mojang hat die Änderung abgelehnt (403).".into(),
        _ => {
            let msg = body.as_ref().and_then(|b| b["errorMessage"].as_str().or(b["error"].as_str()).or(b["path"].as_str()));
            format!("Mojang hat die Änderung abgelehnt (HTTP {status}{}).", msg.map(|m| format!(": {}", m.chars().take(120).collect::<String>())).unwrap_or_default())
        }
    }
}

/// Mojang akzeptiert beim Hochladen nur 64×64 oder 64×32 (HD-Skins gibt es nur lokal).
pub fn uploadable(png: &[u8]) -> bool {
    if png.len() < 24 { return false; }
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    w == 64 && (h == 64 || h == 32)
}

/// Skin zum Konto hochladen. variant: "classic" (breit) oder "slim" (schmal).
pub fn upload_skin(token: &str, png: &[u8], variant: &str) -> Result<()> {
    if !uploadable(png) { bail!("Mojang nimmt nur Skins mit 64×64 (oder 64×32) Pixeln an. HD-Skins bleiben lokal."); }
    let part = reqwest::blocking::multipart::Part::bytes(png.to_vec()).file_name("skin.png").mime_str("image/png")?;
    let form = reqwest::blocking::multipart::Form::new().text("variant", if variant == "slim" { "slim" } else { "classic" }).part("file", part);
    let res = client().post(format!("{API}/skins")).bearer_auth(token).multipart(form).timeout(Duration::from_secs(20)).send()
        .map_err(|e| anyhow!("Keine Verbindung zu Mojang ({}).", crate::util::net_err(&e)))?;
    let status = res.status().as_u16();
    if !res.status().is_success() { bail!("{}", explain(status, &res.json::<Value>().ok())); }
    Ok(())
}

/// Aktive Cape ändern: `Some(id)` setzt sie, `None` blendet die Cape aus.
pub fn set_active_cape(token: &str, id: Option<&str>) -> Result<()> {
    let url = format!("{API}/capes/active");
    let req = match id {
        Some(i) => client().put(&url).json(&serde_json::json!({ "capeId": i })),
        None => client().delete(&url),
    };
    let res = req.bearer_auth(token).timeout(Duration::from_secs(20)).send()
        .map_err(|e| anyhow!("Keine Verbindung zu Mojang ({}).", crate::util::net_err(&e)))?;
    let status = res.status().as_u16();
    if !res.status().is_success() { bail!("{}", explain(status, &res.json::<Value>().ok())); }
    Ok(())
}
