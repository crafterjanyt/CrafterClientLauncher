//! News (entspricht news:get in main.js).
use crate::config;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct NewsItem { pub image: String, pub title: String, pub text: String, pub date: String }

fn cut(v: &Value, max: usize) -> String {
    v.as_str().map(|s| s.chars().take(max).collect()).unwrap_or_default()
}

/// Liest die Einträge aus einem Wert: entweder ein Array oder `{ "news": [...] }`.
fn items_of(v: &Value) -> Vec<Value> {
    if let Some(a) = v.as_array() { return a.clone(); }
    v.get("news").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Toleranter Parser: akzeptiert auch mehrere JSON-Dokumente hintereinander
/// (z. B. zwei `{ "news": [...] }`-Blöcke) und führt sie zusammen.
fn parse(text: &str) -> Result<Vec<Value>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut all = Vec::new();
    for doc in serde_json::Deserializer::from_str(text).into_iter::<Value>() {
        match doc {
            Ok(v) => all.extend(items_of(&v)),
            Err(e) => {
                if all.is_empty() { return Err(format!("JSON ungültig: {e}")); }
                break; // vorhandene Einträge behalten
            }
        }
    }
    Ok(all)
}

pub fn fetch() -> Option<Vec<NewsItem>> {
    if !config::NEWS_URL.to_lowercase().starts_with("https://") { return None; }
    let res = match crate::util::client().get(config::NEWS_URL).timeout(Duration::from_secs(8)).send() {
        Ok(r) => r,
        Err(e) => { eprintln!("[news] Anfrage fehlgeschlagen: {}", crate::util::net_err(&e)); return None; }
    };
    if !res.status().is_success() { eprintln!("[news] HTTP {}", res.status()); return None; }
    let text = match res.text() {
        Ok(t) => t,
        Err(e) => { eprintln!("[news] Antwort nicht lesbar: {e}"); return None; }
    };
    let list = match parse(&text) {
        Ok(l) => l,
        Err(e) => { eprintln!("[news] {e}"); return None; }
    };
    Some(list.iter().take(6).map(|n| NewsItem {
        image: n["image"].as_str().filter(|s| s.to_lowercase().starts_with("https://")).unwrap_or("").into(),
        title: cut(&n["title"], 80), text: cut(&n["text"], 300), date: cut(&n["date"], 30),
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zwei_bloecke_werden_zusammengefuehrt() {
        let s = r#"{"news":[{"title":"A"}]}
{"news":[{"title":"B"}]}"#;
        let l = parse(s).unwrap();
        assert_eq!(l.len(), 2);
    }
    #[test]
    fn normales_json_und_array() {
        assert_eq!(parse(r#"{"news":[{"title":"A"},{"title":"B"}]}"#).unwrap().len(), 2);
        assert_eq!(parse(r#"[{"title":"A"}]"#).unwrap().len(), 1);
    }
    #[test]
    fn muell_ist_fehler() { assert!(parse("<html>").is_err()); }
}

/// Lädt ein News-Bild (max. 5 MB).
pub fn fetch_image(url: &str) -> Option<Vec<u8>> {
    let res = crate::util::client().get(url).timeout(Duration::from_secs(8)).send().ok()?;
    if !res.status().is_success() { return None; }
    let b = res.bytes().ok()?;
    (b.len() < 5_000_000).then(|| b.to_vec())
}
