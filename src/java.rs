//! Java finden/herunterladen (entspricht src/launcher/java.js).
use crate::util::{download, DlOpts};
use anyhow::{anyhow, bail, Result};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

fn system_java_major() -> u32 {
    let mut c = Command::new("java");
    let Ok(out) = quiet(c.arg("-version")).output() else { return 0 };
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let re = Regex::new(r#"version "(\d+)(?:\.(\d+))?"#).unwrap();
    let Some(m) = re.captures(&text) else { return 0 };
    let major: u32 = m[1].parse().unwrap_or(0);
    if major == 1 { m.get(2).and_then(|x| x.as_str().parse().ok()).unwrap_or(0) } else { major }
}

fn download_java(game_dir: &Path, major: u32, status: &dyn Fn(f32, String)) -> Result<()> {
    if !cfg!(windows) {
        bail!("Der Launcher unterstützt nur Windows.");
    }
    let arch = if std::env::consts::ARCH == "aarch64" { "aarch64" } else { "x64" };
    let url = format!("https://api.adoptium.net/v3/binary/latest/{major}/ga/windows/{arch}/jre/hotspot/normal/eclipse");
    let runtime = game_dir.join("runtime");
    let zip_path = runtime.join(format!("jre-{major}.zip"));
    let tmp = runtime.join("_entpackt");
    let target = runtime.join(format!("java-{major}"));

    download(&url, &zip_path, &DlOpts::default(), Some(&|got, total| {
        let mb = got / 1_048_576;
        status(if total > 0 { got as f32 / total as f32 } else { 0.0 }, format!("Java {major} laden ({mb} MB) …"));
    }))?;

    status(1.0, format!("Java {major} entpacken …"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path)?)?;
    archive.extract(&tmp)?;
    let inner = fs::read_dir(&tmp)?
        .filter_map(|e| e.ok())
        .find(|e| e.path().is_dir())
        .ok_or_else(|| anyhow!("Das heruntergeladene Java-Paket ist leer."))?;
    let _ = fs::remove_dir_all(&target);
    fs::rename(inner.path(), &target)?;
    let _ = fs::remove_dir_all(&tmp);
    let _ = fs::remove_file(&zip_path);
    Ok(())
}

/// Reihenfolge: eigenes Java des Launchers -> Java des Systems -> neu herunterladen
pub fn find_java(game_dir: &Path, required: u32, status: &dyn Fn(f32, String)) -> Result<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let managed = game_dir.join("runtime").join(format!("java-{required}")).join("bin").join(exe);
    if managed.exists() {
        return Ok(managed);
    }
    if system_java_major() >= required {
        return Ok(PathBuf::from("java"));
    }
    download_java(game_dir, required, status)?;
    if !managed.exists() {
        bail!("Java wurde entpackt, aber java.exe fehlt.");
    }
    Ok(managed)
}
