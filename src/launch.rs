//! Spielstart (entspricht src/launcher/launch.js).
use crate::config;
use crate::instances::Instance;
use crate::java::{find_java, quiet};
use crate::modrinth::get_fabric_api_file;
use crate::profile as P;
use crate::settings::Settings;
use crate::util::{download, run_pool, DlOpts};
use crate::{fabric, mojang};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Microsoft-Zugang (Etappe 2). Ohne Auth startet Minecraft offline.
#[derive(Clone)]
pub struct Auth { pub name: String, pub uuid: String, pub token: String }

pub struct LaunchReq<'a> {
    pub settings: &'a Settings,
    pub instance: &'a Instance,
    pub game_dir: &'a Path,
    pub instance_dir: &'a Path,
    pub quick_world: Option<String>,
    pub quick_server: Option<String>,
    pub auth: Option<Auth>,
    /// authlib-injector (Jar, lokale API-Adresse): zeigt den gewählten Skin auch im Offline-Modus
    pub skin_agent: Option<(PathBuf, String)>,
}

fn validate(s: &Settings, use_client: bool) -> Result<()> {
    if !Regex::new(r"^[A-Za-z0-9_]{3,16}$").unwrap().is_match(&s.player_name) {
        bail!("Der Name muss 3–16 Zeichen lang sein (Buchstaben, Zahlen, _).");
    }
    if !(1024..=32768).contains(&s.ram_mb) {
        bail!("Der Arbeitsspeicher ist ungültig.");
    }
    if use_client && !s.client_jar.is_empty() && !Path::new(&s.client_jar).exists() {
        bail!("Die gewählte CrafterClient-Datei wurde nicht gefunden.");
    }
    Ok(())
}

fn hide_on_windows(dir: &Path) {
    if cfg!(windows) {
        let mut c = Command::new("attrib");
        let _ = quiet(c.arg("+h").arg(dir)).status();
    }
}

fn tail_of(file: &Path, lines: usize) -> String {
    let t = fs::read_to_string(file).unwrap_or_default();
    let v: Vec<&str> = t.trim().lines().collect();
    v[v.len().saturating_sub(lines)..].join("\n")
}

/// Meldet den Fortschritt höchstens alle 120 ms (außer mit `force`).
struct Reporter<'a> { cb: &'a (dyn Fn(u32, String) + Sync), last: Mutex<Instant> }
impl<'a> Reporter<'a> {
    fn new(cb: &'a (dyn Fn(u32, String) + Sync)) -> Self {
        Self { cb, last: Mutex::new(Instant::now() - Duration::from_secs(1)) }
    }
    fn report(&self, percent: f32, text: impl Into<String>, force: bool) {
        let mut l = self.last.lock().unwrap();
        if !force && l.elapsed() < Duration::from_millis(120) { return; }
        *l = Instant::now();
        (self.cb)(percent.round() as u32, text.into());
    }
}

pub fn launch_game(req: LaunchReq, on_progress: &(dyn Fn(u32, String) + Sync)) -> Result<Child> {
    let use_client = req.instance.crafter_client;
    let settings = req.settings;
    validate(settings, use_client)?;
    fs::create_dir_all(req.instance_dir)?;
    let r = Reporter::new(on_progress);
    let mc = if req.instance.mc_version.is_empty() { config::MC_VERSION } else { &req.instance.mc_version };
    let gd = req.game_dir;

    // 1) Versionsdaten (Minecraft + Fabric)
    r.report(1.0, format!("Minecraft {mc} nachschlagen …"), true);
    let vanilla = mojang::get_version_json(gd, mc)?;
    r.report(4.0, "Fabric nachschlagen …", true);
    let fab = fabric::get_profile(gd, mc)?;
    let profile = P::merge_profiles(&vanilla, &fab);

    // 2) Java
    let java_major = vanilla["javaVersion"]["majorVersion"].as_u64().map(|v| v as u32).unwrap_or(config::DEFAULT_JAVA_MAJOR);
    r.report(8.0, format!("Java {java_major} suchen …"), true);
    let java = find_java(gd, java_major, &|frac, text| r.report(8.0 + 22.0 * frac, text, false))?;

    // 3) Bibliotheken + Client-Jar
    struct File { url: String, dest: PathBuf, sha1: Option<String>, size: Option<u64> }
    let libs = P::resolve_libraries(profile["libraries"].as_array().map(|v| v.as_slice()).unwrap_or(&[]));
    let client_jar = gd.join("versions").join(mc).join(format!("{mc}.jar"));
    let mut files: Vec<File> = libs.iter().map(|l| File {
        url: l.url.clone(), dest: gd.join("libraries").join(&l.path), sha1: l.sha1.clone(), size: l.size,
    }).collect();
    let cdl = &profile["downloads"]["client"];
    files.push(File {
        url: cdl["url"].as_str().ok_or_else(|| anyhow!("Minecraft-Client ohne Download-URL."))?.into(),
        dest: client_jar.clone(), sha1: cdl["sha1"].as_str().map(String::from), size: cdl["size"].as_u64(),
    });
    let done = AtomicUsize::new(0);
    let total = files.len();
    run_pool(&files, 8, |f| {
        download(&f.url, &f.dest, &DlOpts { sha1: f.sha1.as_deref(), size: f.size }, None)?;
        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
        r.report(30.0 + 25.0 * d as f32 / total as f32, format!("Bibliotheken laden ({d}/{total}) …"), false);
        Ok(())
    })?;

    // 4) Assets
    let ai = &profile["assetIndex"];
    let ai_id = ai["id"].as_str().unwrap_or("").to_string();
    let assets_dir = gd.join("assets");
    let index_file = assets_dir.join("indexes").join(format!("{ai_id}.json"));
    download(ai["url"].as_str().unwrap_or(""), &index_file, &DlOpts { sha1: ai["sha1"].as_str(), size: None }, None)?;
    let index: Value = serde_json::from_slice(&fs::read(&index_file)?)?;
    let mut seen = std::collections::HashSet::new();
    let objects: Vec<(String, u64)> = index["objects"].as_object().map(|o| {
        o.values().filter_map(|v| {
            let h = v["hash"].as_str()?.to_string();
            seen.insert(h.clone()).then(|| (h, v["size"].as_u64().unwrap_or(0)))
        }).collect()
    }).unwrap_or_default();
    done.store(0, Ordering::Relaxed);
    let total = objects.len();
    run_pool(&objects, 16, |(hash, size)| {
        let h2 = &hash[..2];
        download(
            &format!("https://resources.download.minecraft.net/{h2}/{hash}"),
            &assets_dir.join("objects").join(h2).join(hash),
            &DlOpts { sha1: None, size: Some(*size) }, None,
        )?;
        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
        r.report(55.0 + 37.0 * d as f32 / total.max(1) as f32, format!("Spieldateien laden ({d}/{total}) …"), false);
        Ok(())
    })?;

    // 5) CrafterClient als Mod bereitstellen (liegt im versteckten Ordner, per -Dfabric.addMods)
    r.report(93.0, "CrafterClient einrichten …", true);
    let mods_dir = req.instance_dir.join("mods");
    fs::create_dir_all(&mods_dir)?;
    let _ = fs::remove_file(mods_dir.join("CrafterClient.jar"));
    let hidden_dir = gd.join(".internal");
    fs::create_dir_all(&hidden_dir)?;
    hide_on_windows(&hidden_dir);
    let mut hidden_jar = hidden_dir.join("crafterclient.jar");
    if use_client && !settings.client_jar.is_empty() {
        let st = fs::metadata(&settings.client_jar)?;
        let mtime = st.modified()?.duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        hidden_jar = hidden_dir.join(format!("crafterclient-{}-{mtime}.jar", st.len()));
        if !hidden_jar.exists() { fs::copy(&settings.client_jar, &hidden_jar)?; }
        let old = Regex::new(r"^crafterclient(-.*)?\.jar$").unwrap();
        for e in fs::read_dir(&hidden_dir)?.flatten() {
            if old.is_match(&e.file_name().to_string_lossy()) && e.path() != hidden_jar {
                let _ = fs::remove_file(e.path()); // gesperrte (laufende) bleiben liegen
            }
        }
    }

    r.report(94.0, "Fabric API prüfen …", true);
    let api = get_fabric_api_file(gd, mc)?;
    let api_re = Regex::new(r"(?i)^fabric-api-.*\.jar$").unwrap();
    for e in fs::read_dir(&mods_dir)?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if api_re.is_match(&n) && n != api.filename { let _ = fs::remove_file(e.path()); }
    }
    download(&api.url, &mods_dir.join(&api.filename), &DlOpts { sha1: api.sha1.as_deref(), size: api.size }, None)?;

    // 6) Startbefehl
    let natives = gd.join("natives").join(mc);
    fs::create_dir_all(&natives)?;
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut cp: Vec<String> = libs.iter().map(|l| gd.join("libraries").join(&l.path).to_string_lossy().into()).collect();
    cp.push(client_jar.to_string_lossy().into());
    let classpath = cp.join(sep);

    let auth = req.auth.as_ref();
    let mut vars: HashMap<&str, String> = HashMap::new();
    vars.insert("auth_player_name", auth.map(|a| a.name.clone()).unwrap_or_else(|| settings.player_name.clone()));
    vars.insert("version_name", profile["id"].as_str().unwrap_or("").into());
    vars.insert("game_directory", req.instance_dir.to_string_lossy().into());
    vars.insert("assets_root", assets_dir.to_string_lossy().into());
    vars.insert("assets_index_name", ai_id);
    vars.insert("auth_uuid", auth.map(|a| a.uuid.clone()).unwrap_or_else(|| P::offline_uuid(&settings.player_name)));
    vars.insert("auth_access_token", auth.map(|a| a.token.clone()).unwrap_or_else(|| "0".into()));
    vars.insert("clientid", String::new());
    vars.insert("auth_xuid", String::new());
    vars.insert("user_type", if auth.is_some() { "msa" } else { "legacy" }.into());
    vars.insert("version_type", profile["type"].as_str().unwrap_or("release").into());
    vars.insert("natives_directory", natives.to_string_lossy().into());
    vars.insert("launcher_name", config::LAUNCHER_NAME.into());
    vars.insert("launcher_version", config::LAUNCHER_VERSION.into());
    vars.insert("classpath", classpath.clone());
    vars.insert("classpath_separator", sep.into());
    vars.insert("library_directory", gd.join("libraries").to_string_lossy().into());

    let empty = vec![];
    let mut jvm_args = P::expand_args(profile["arguments"]["jvm"].as_array().unwrap_or(&empty), &vars);
    let game_list = profile["arguments"]["game"].as_array().unwrap_or(&empty);
    let game_args = if !game_list.is_empty() {
        P::expand_args(game_list, &vars)
    } else {
        let legacy: Vec<Value> = profile["minecraftArguments"].as_str().unwrap_or("").split(' ').map(|s| Value::String(s.into())).collect();
        P::expand_args(&legacy, &vars)
    };
    if !jvm_args.iter().any(|a| a == "-cp" || a == "-classpath") {
        jvm_args.push("-cp".into());
        jvm_args.push(classpath);
    }

    let mut extra = vec![];
    if use_client && !settings.client_jar.is_empty() {
        extra.push(format!("-Dfabric.addMods={}", hidden_jar.display()));
    }
    let mut quick: Vec<String> = req.quick_world.iter().flat_map(|w| ["--quickPlaySingleplayer".to_string(), w.clone()]).collect();
    if let Some(server) = &req.quick_server {
        let minor = Regex::new(r"^1\.(\d+)").unwrap().captures(mc).and_then(|c| c[1].parse::<u32>().ok());
        if minor.map(|m| m < 20).unwrap_or(false) {
            let m = Regex::new(r"^(.*?)(?::(\d+))?$").unwrap().captures(server).unwrap();
            quick = vec!["--server".into(), m[1].into(), "--port".into(), m.get(2).map(|p| p.as_str()).unwrap_or("25565").into()];
        } else {
            quick = vec!["--quickPlayMultiplayer".into(), server.clone()];
        }
    }

    let mut args = vec![format!("-Xmx{}M", settings.ram_mb)];
    if let Some((jar, api)) = &req.skin_agent { args.push(format!("-javaagent:{}={api}", jar.display())); }
    args.extend(extra);
    args.extend(jvm_args);
    args.push(profile["mainClass"].as_str().unwrap_or("").into());
    args.extend(game_args);
    args.extend(quick);

    // 7) Starten
    r.report(96.0, "Minecraft startet …", true);
    let log_dir = req.instance_dir.join("logs");
    fs::create_dir_all(&log_dir)?;
    let log_file = log_dir.join("launcher-game.log");
    let out = fs::File::create(&log_file)?;
    let mut cmd = Command::new(&java);
    cmd.args(&args).current_dir(req.instance_dir).stdin(Stdio::null())
        .stdout(Stdio::from(out.try_clone()?)).stderr(Stdio::from(out));
    let mut child = quiet(&mut cmd).spawn().map_err(|e| anyhow!("Java konnte nicht gestartet werden: {e}"))?;

    // Stürzt Minecraft in den ersten 10 Sekunden ab, wird das als Fehler gemeldet.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if let Some(status) = child.try_wait()? {
            if status.success() { break; }
            bail!("Minecraft wurde sofort beendet (Code {}).\n{}\n\nLog: {}",
                status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into()),
                tail_of(&log_file, 12), log_file.display());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    r.report(100.0, "Minecraft läuft. Viel Spaß!", true);
    Ok(child)
}
