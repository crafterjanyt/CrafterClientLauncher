//! Mojang-Profile, Regeln, Bibliotheken, Argumente (entspricht src/launcher/profile.js).

use md5::{Digest, Md5};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashMap;

fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "x86",
        o => o,
    }
}

fn os_name() -> &'static str {
    if cfg!(windows) { "windows" } else if cfg!(target_os = "macos") { "osx" } else { "linux" }
}

fn os_release() -> String {
    os_info::get().version().to_string()
}

fn os_matches(rule: Option<&Value>) -> bool {
    let Some(rule) = rule else { return true };
    if let Some(n) = rule.get("name").and_then(Value::as_str) {
        if n != os_name() {
            return false;
        }
    }
    if let Some(a) = rule.get("arch").and_then(Value::as_str) {
        if a != arch() {
            return false;
        }
    }
    if let Some(v) = rule.get("version").and_then(Value::as_str) {
        match Regex::new(v) {
            Ok(re) => {
                if !re.is_match(&os_release()) {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    true
}

/// Mojang-Regeln: Start = verboten, jede passende Regel setzt erlaubt/verboten.
pub fn rules_allow(rules: Option<&Value>, features: &HashMap<String, bool>) -> bool {
    let Some(rules) = rules.and_then(Value::as_array) else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for r in rules {
        let mut m = os_matches(r.get("os"));
        if m {
            if let Some(f) = r.get("features").and_then(Value::as_object) {
                m = f.iter().all(|(k, v)| {
                    features.get(k).copied().unwrap_or(false) == v.as_bool().unwrap_or(false)
                });
            }
        }
        if m {
            allowed = r.get("action").and_then(Value::as_str) == Some("allow");
        }
    }
    allowed
}

pub fn maven_path(name: &str) -> String {
    let mut it = name.splitn(2, '@');
    let coords = it.next().unwrap_or("");
    let ext = it.next().unwrap_or("jar");
    let p: Vec<&str> = coords.split(':').collect();
    let (g, a, v) = (p.first().copied().unwrap_or(""), p.get(1).copied().unwrap_or(""), p.get(2).copied().unwrap_or(""));
    let c = p.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    format!("{}/{a}/{v}/{a}-{v}{c}.{ext}", g.replace('.', "/"))
}

pub fn lib_key(name: &str) -> String {
    let coords = name.split('@').next().unwrap_or("");
    let p: Vec<&str> = coords.split(':').collect();
    let c = p.get(3).map(|c| format!(":{c}")).unwrap_or_default();
    format!("{}:{}{c}", p.first().copied().unwrap_or(""), p.get(1).copied().unwrap_or(""))
}

#[derive(Debug, Clone)]
pub struct Lib {
    pub path: String,
    pub url: String,
    pub sha1: Option<String>,
    pub size: Option<u64>,
}

/// Bibliotheken, die auf diesem PC gebraucht werden (spätere Einträge überschreiben frühere).
pub fn resolve_libraries(libraries: &[Value]) -> Vec<Lib> {
    let none = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, Lib> = HashMap::new();
    for lib in libraries {
        if !rules_allow(lib.get("rules"), &none) {
            continue;
        }
        let name = lib.get("name").and_then(Value::as_str).unwrap_or("");
        let entry = if let Some(dl) = lib.get("downloads") {
            match dl.get("artifact") {
                Some(a) => Lib {
                    path: a["path"].as_str().unwrap_or("").to_string(),
                    url: a["url"].as_str().unwrap_or("").to_string(),
                    sha1: a["sha1"].as_str().map(String::from),
                    size: a["size"].as_u64(),
                },
                None => continue, // nur Klassifizierer (alte Natives)
            }
        } else {
            let p = maven_path(name);
            let base = lib.get("url").and_then(Value::as_str).unwrap_or("https://libraries.minecraft.net/");
            Lib {
                url: format!("{base}{p}"),
                path: p,
                sha1: lib.get("sha1").and_then(Value::as_str).map(String::from),
                size: lib.get("size").and_then(Value::as_u64),
            }
        };
        let key = lib_key(name);
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.insert(key, entry);
    }
    order.into_iter().filter_map(|k| map.remove(&k)).collect()
}

fn arr<'a>(v: &'a Value, a: &str, b: &str) -> Vec<Value> {
    v.get(a).and_then(|x| x.get(b)).and_then(Value::as_array).cloned().unwrap_or_default()
}

pub fn merge_profiles(vanilla: &Value, fabric: &Value) -> Value {
    let mut libs = vanilla["libraries"].as_array().cloned().unwrap_or_default();
    libs.extend(fabric["libraries"].as_array().cloned().unwrap_or_default());
    let mut game = arr(vanilla, "arguments", "game");
    game.extend(arr(fabric, "arguments", "game"));
    let mut jvm = arr(vanilla, "arguments", "jvm");
    jvm.extend(arr(fabric, "arguments", "jvm"));
    json!({
        "id": fabric["id"], "mainClass": fabric["mainClass"], "type": vanilla["type"],
        "javaVersion": vanilla["javaVersion"], "assetIndex": vanilla["assetIndex"],
        "assets": vanilla["assets"], "downloads": vanilla["downloads"],
        "minecraftArguments": vanilla["minecraftArguments"],
        "libraries": libs,
        "arguments": { "game": game, "jvm": jvm }
    })
}

fn substitute(s: &str, vars: &HashMap<&str, String>) -> String {
    let re = Regex::new(r"\$\{(\w+)\}").unwrap();
    re.replace_all(s, |c: &regex::Captures| vars.get(&c[1]).cloned().unwrap_or_default()).into_owned()
}

/// Option mit leerem Wert ("--clientId" "") wird komplett weggelassen.
fn drop_empty_options(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i].starts_with("--") && args.get(i + 1).map(|s| s.is_empty()).unwrap_or(false) {
            i += 2;
            continue;
        }
        out.push(args[i].clone());
        i += 1;
    }
    out
}

pub fn expand_args(list: &[Value], vars: &HashMap<&str, String>) -> Vec<String> {
    let features = HashMap::new();
    let mut out = Vec::new();
    for a in list {
        if let Some(s) = a.as_str() {
            out.push(substitute(s, vars));
        } else if rules_allow(a.get("rules"), &features) {
            match a.get("value") {
                Some(Value::Array(v)) => {
                    for x in v {
                        out.push(substitute(x.as_str().unwrap_or(""), vars));
                    }
                }
                Some(Value::String(s)) => out.push(substitute(s, vars)),
                _ => {}
            }
        }
    }
    drop_empty_options(out)
}

pub fn offline_uuid(name: &str) -> String {
    let mut b: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    hex::encode(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uuid_matches_node() {
        // Referenzwerte aus dem Original (src/launcher/profile.js, Node)
        for (name, want) in REF_UUIDS { assert_eq!(&offline_uuid(name), want, "{name}"); }
    }

    #[test]
    fn maven_and_keys() {
        assert_eq!(maven_path("net.fabricmc:fabric-loader:0.16.9"), "net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar");
        assert_eq!(maven_path("a.b:c:1.0:nat@zip"), "a/b/c/1.0/c-1.0-nat.zip");
        assert_eq!(lib_key("a.b:c:1.0:nat@zip"), "a.b:c:nat");
    }

    #[test]
    fn args_and_rules() {
        let mut vars = HashMap::new();
        vars.insert("x", "1".to_string());
        vars.insert("empty", String::new());
        let list = vec![
            json!("--a=${x}"), json!("--clientId"), json!("${empty}"),
            json!({"rules":[{"action":"allow","os":{"name":"windows"}}],"value":["-W","${x}"]}),
            json!({"rules":[{"action":"allow","features":{"is_demo_user":true}}],"value":"--demo"}),
        ];
        let out = expand_args(&list, &vars);
        let win = if cfg!(windows) { vec!["-W".to_string(), "1".into()] } else { vec![] };
        let mut want = vec!["--a=1".to_string()];
        want.extend(win);
        assert_eq!(out, want);
    }

    #[test]
    fn libraries_dedupe_last_wins() {
        let libs = vec![
            json!({"name":"g:a:1","downloads":{"artifact":{"path":"g/a/1/a-1.jar","url":"u1","sha1":"s","size":1}}}),
            json!({"name":"g:a:2","downloads":{"artifact":{"path":"g/a/2/a-2.jar","url":"u2","sha1":"s","size":2}}}),
            json!({"name":"x:y:1","url":"https://m/"}),
        ];
        let r = resolve_libraries(&libs);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].path, "g/a/2/a-2.jar");
        assert_eq!(r[1].url, "https://m/x/y/1/y-1.jar");
    }
}
#[cfg(test)]
const REF_UUIDS: &[(&str,&str)] = &[("Player","a01e3843e5213998958af459800e4d11"),("Crafter_123","4b5fd0214a723ba9965573cf5461461a"),("abc","3d5cec06bd1531fa982f5dac8c06f1c7")];
