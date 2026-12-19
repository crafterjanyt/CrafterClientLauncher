//! Discord Rich Presence (entspricht src/launcher/discord.js).
//!
//!  - Solange der Launcher offen ist: Anzeige „CrafterClient“ mit Zeitnehmer (Launcher-Zeit).
//!  - Spielt man: die Version steht dabei, und es läuft der Zeitnehmer der Instanz (startet bei 0, bzw. läuft dort
//!    weiter, wo diese Instanz zuletzt aufgehört hat). Der Launcher-Zeitnehmer ist währenddessen pausiert.
//!  - Schließt man Minecraft: der Launcher-Zeitnehmer läuft ohne Version dort weiter, wo er pausiert wurde.
//!
//! Der Text „CrafterClient“ kommt vom NAMEN der Discord-Anwendung (Developer Portal), das Bild vom Asset mit dem
//! Namen aus config.rs (DISCORD_LOGO_KEY). Läuft Discord nicht oder ist keine Client-ID eingetragen, passiert einfach
//! nichts. Die Verbindung läuft in einem eigenen Thread und blockiert die Oberfläche nie.
//!
//! Gesprochen wird das Discord-IPC-Protokoll direkt (Named Pipe `\\.\pipe\discord-ipc-N` unter Windows, Unix-Socket
//! sonst): Jeder Frame besteht aus Opcode (u32 LE), Länge (u32 LE) und JSON.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Was Discord gerade zeigen soll.
#[derive(Clone, PartialEq, Debug)]
pub struct Activity {
    /// zweite Zeile, z. B. „Version 26.3“ (bei der reinen Launcher-Anzeige leer)
    pub details: Option<String>,
    /// Beginn des Zeitnehmers in ms seit 1970. Ein „künstlicher“ Start (jetzt minus schon gelaufene Zeit)
    /// lässt den Zeitnehmer dort weiterlaufen, wo er aufgehört hat.
    pub start_ms: u64,
}

/// Nimmt die gewünschte Anzeige entgegen (echte Verbindung oder im Test eine Attrappe).
pub trait Sink {
    fn set(&self, a: Option<Activity>);
}

// ---------- Verbindung ----------

trait Conn: Read + Write + Send {}
impl<T: Read + Write + Send> Conn for T {}

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

#[cfg(windows)]
fn open_pipe(n: u32) -> io::Result<Box<dyn Conn>> {
    let f = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}"))?;
    Ok(Box::new(f))
}

#[cfg(not(windows))]
fn open_pipe(n: u32) -> io::Result<Box<dyn Conn>> {
    use std::os::unix::net::UnixStream;
    let mut bases: Vec<String> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().filter_map(|k| std::env::var(k).ok()).collect();
    bases.push("/tmp".into());
    let mut last = io::Error::new(io::ErrorKind::NotFound, "Discord nicht gefunden");
    for b in bases {
        // normale Installation, Flatpak, Snap
        for sub in ["", "/app/com.discord.Discord", "/snap.discord"] {
            match UnixStream::connect(format!("{b}{sub}/discord-ipc-{n}")) {
                Ok(s) => return Ok(Box::new(s)),
                Err(e) => last = e,
            }
        }
    }
    Err(last)
}

fn write_frame(c: &mut dyn Conn, op: u32, payload: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut buf = Vec::with_capacity(8 + body.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
    buf.extend_from_slice(&body);
    c.write_all(&buf)?; // ein Stück, damit Header und Inhalt nicht getrennt ankommen
    c.flush()
}

fn read_frame(c: &mut dyn Conn) -> io::Result<(u32, Value)> {
    let mut h = [0u8; 8];
    c.read_exact(&mut h)?;
    let op = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
    if len > 1 << 20 { return Err(io::Error::new(io::ErrorKind::InvalidData, "Discord-Antwort zu groß")); }
    let mut buf = vec![0u8; len];
    c.read_exact(&mut buf)?;
    Ok((op, serde_json::from_slice(&buf).unwrap_or(Value::Null)))
}

/// Verbindet sich mit dem ersten laufenden Discord (die Pipes sind von 0 bis 9 durchnummeriert) und meldet die Anwendung an.
fn connect(client_id: &str) -> io::Result<Box<dyn Conn>> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "Discord läuft nicht");
    for n in 0..10 {
        let mut c = match open_pipe(n) { Ok(c) => c, Err(e) => { last = e; continue } };
        let hello = (|| -> io::Result<()> {
            write_frame(&mut *c, OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))?;
            let (op, v) = read_frame(&mut *c)?; // Antwort: READY
            if op == OP_CLOSE || v.get("evt").and_then(Value::as_str) == Some("ERROR") {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Discord hat die Anmeldung abgelehnt"));
            }
            Ok(())
        })();
        match hello { Ok(()) => return Ok(c), Err(e) => last = e }
    }
    Err(last)
}

/// Setzt die Anzeige (None = entfernen) und liest die Antwort, damit sich nichts in der Leitung staut.
fn send_activity(c: &mut dyn Conn, logo_key: &str, nonce: u64, a: Option<&Activity>) -> io::Result<()> {
    let args = match a {
        Some(a) => {
            let mut act = json!({
                "timestamps": { "start": a.start_ms / 1000 }, // Discord erwartet Sekunden
                "assets": { "large_image": logo_key, "large_text": "CrafterClient" },
                "instance": false,
            });
            if let Some(d) = &a.details { act["details"] = json!(d); }
            json!({ "pid": std::process::id(), "activity": act })
        }
        None => json!({ "pid": std::process::id() }),
    };
    write_frame(c, OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce.to_string() }))?;
    loop {
        let (op, v) = read_frame(c)?;
        match op {
            OP_PING => write_frame(c, OP_PONG, &v)?,
            OP_CLOSE => return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "Discord hat die Verbindung geschlossen")),
            _ => return Ok(()), // eine Fehlermeldung von Discord ist nicht schlimm, beim nächsten Update erneut
        }
    }
}

// ---------- Hintergrund-Thread ----------

enum Cmd { Set(Option<Activity>), Quit }

/// Erneut versuchen bzw. die Verbindung prüfen (die Anzeige wird dabei einfach nochmals gesetzt)
const RETRY: Duration = Duration::from_secs(15);

fn worker(client_id: String, logo_key: String, rx: Receiver<Cmd>, done: Sender<()>) {
    let mut conn: Option<Box<dyn Conn>> = None;
    let mut want: Option<Activity> = None;
    let mut dirty = false; // gewünschte Anzeige noch nicht bei Discord angekommen
    let mut nonce = 0u64;
    loop {
        match rx.recv_timeout(RETRY) {
            Ok(Cmd::Set(a)) => { want = a; dirty = true; }
            Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(c) = conn.as_mut() { let _ = send_activity(&mut **c, &logo_key, nonce, None); }
                let _ = done.send(());
                return;
            }
            Err(RecvTimeoutError::Timeout) => { if want.is_some() { dirty = true; } } // Heartbeat: Verbindung prüfen / neu aufbauen
        }
        if !dirty { continue; }
        if want.is_none() && conn.is_none() { dirty = false; continue; } // nichts zu entfernen, nichts zu zeigen
        if conn.is_none() { conn = connect(&client_id).ok(); } // Discord läuft nicht: später noch einmal
        if let Some(c) = conn.as_mut() {
            nonce += 1;
            match send_activity(&mut **c, &logo_key, nonce, want.as_ref()) {
                Ok(()) => dirty = false,
                Err(_) => conn = None, // Discord wurde beendet: beim nächsten Versuch neu verbinden
            }
        }
    }
}

pub struct DiscordPresence {
    tx: Option<Sender<Cmd>>,
    done: Option<Receiver<()>>,
}

impl DiscordPresence {
    /// Ohne gültige Client-ID (nur Ziffern, 15–25 Stellen) ist die Anzeige aus und es startet nichts.
    pub fn new(client_id: &str, logo_key: &str) -> Self {
        let valid = (15..=25).contains(&client_id.len()) && client_id.bytes().all(|b| b.is_ascii_digit());
        if !valid { return Self { tx: None, done: None }; }
        let (tx, rx) = channel();
        let (done_tx, done_rx) = channel();
        let (id, key) = (client_id.to_string(), logo_key.to_string());
        let spawned = std::thread::Builder::new().name("discord-presence".into()).spawn(move || worker(id, key, rx, done_tx)).is_ok();
        if spawned { Self { tx: Some(tx), done: Some(done_rx) } } else { Self { tx: None, done: None } }
    }

    /// Entfernt die Anzeige und beendet die Verbindung (wartet höchstens kurz, der Launcher soll nicht hängen).
    pub fn destroy(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Cmd::Quit);
            if let Some(d) = self.done.take() { let _ = d.recv_timeout(Duration::from_millis(700)); }
        }
    }
}

impl Sink for DiscordPresence {
    fn set(&self, a: Option<Activity>) { if let Some(tx) = &self.tx { let _ = tx.send(Cmd::Set(a)); } }
}

impl Drop for DiscordPresence {
    fn drop(&mut self) { self.destroy(); }
}

// ---------- Zeitnehmer ----------

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

/// Ein Zeitnehmer: `acc` = bisher gelaufene ms, `since` = Beginn des laufenden Abschnitts (None = pausiert)
#[derive(Default, Clone)]
struct Span { acc: u64, since: Option<u64> }

struct InstRec { span: Span, mc_version: String }

/// Verwaltet die Zeitnehmer und sagt der Anzeige (`Sink::set`), was gerade zu zeigen ist.
///  launcher:  Zeit, in der gerade KEIN Spiel läuft (pausiert, solange gespielt wird)
///  instances: je Instanz die Zeit, in der sie lief (läuft sie erneut an, geht ihr Zeitnehmer weiter)
/// Laufen mehrere Instanzen gleichzeitig, zeigt Discord die zuletzt gestartete; endet sie, die davor gestartete
/// (mit ihrem Zeitnehmer).
pub struct PresenceTracker<S: Sink = DiscordPresence> {
    sink: S,
    now: fn() -> u64,
    launcher: Span,
    instances: HashMap<String, InstRec>,
    running: Vec<String>, // Instanz-IDs in Startreihenfolge
}

impl PresenceTracker {
    pub fn new(client_id: &str, logo_key: &str) -> Self {
        Self::with(DiscordPresence::new(client_id, logo_key), now_ms)
    }

    /// Launcher wird geschlossen: Anzeige entfernen
    pub fn shutdown(&mut self) { self.sink.destroy(); }
}

impl<S: Sink> PresenceTracker<S> {
    fn with(sink: S, now: fn() -> u64) -> Self {
        Self { sink, now, launcher: Span::default(), instances: HashMap::new(), running: vec![] }
    }

    /// Launcher wurde geöffnet
    pub fn start(&mut self) {
        if self.launcher.since.is_none() && self.running.is_empty() { self.launcher.since = Some((self.now)()); }
        self.update();
    }

    pub fn instance_started(&mut self, id: &str, mc_version: &str) {
        if self.running.iter().any(|x| x == id) { return; }
        let t = (self.now)();
        if let Some(s) = self.launcher.since.take() { self.launcher.acc += t.saturating_sub(s); } // Launcher-Zeit pausieren
        let rec = self.instances.entry(id.to_string()).or_insert_with(|| InstRec { span: Span::default(), mc_version: mc_version.to_string() });
        rec.span.since = Some(t);
        rec.mc_version = mc_version.to_string();
        self.running.push(id.to_string());
        self.update();
    }

    pub fn instance_ended(&mut self, id: &str) {
        let t = (self.now)();
        let Some(rec) = self.instances.get_mut(id) else { return };
        let Some(s) = rec.span.since.take() else { return };
        rec.span.acc += t.saturating_sub(s); // Zeit dieser Instanz merken: Startet sie wieder, geht es dort weiter
        self.running.retain(|x| x != id);
        if self.running.is_empty() { self.launcher.since = Some(t); } // kein Spiel mehr: Launcher-Zeit läuft weiter
        self.update();
    }

    /// Was Discord gerade zeigen soll
    pub fn current(&self) -> Option<Activity> {
        if let Some(rec) = self.running.last().and_then(|id| self.instances.get(id)) {
            let since = rec.span.since?;
            return Some(Activity { details: Some(format!("Version {}", rec.mc_version)), start_ms: since.saturating_sub(rec.span.acc) });
        }
        self.launcher.since.map(|s| Activity { details: None, start_ms: s.saturating_sub(self.launcher.acc) })
    }

    fn update(&self) { self.sink.set(self.current()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    thread_local! { static CLOCK: Cell<u64> = Cell::new(1_000_000); }
    fn clock() -> u64 { CLOCK.with(|c| c.get()) }
    fn advance(ms: u64) { CLOCK.with(|c| c.set(c.get() + ms)); }

    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<Vec<Option<Activity>>>>);
    impl Sink for Fake { fn set(&self, a: Option<Activity>) { self.0.borrow_mut().push(a); } }

    fn tracker() -> (PresenceTracker<Fake>, Fake) {
        CLOCK.with(|c| c.set(1_000_000));
        let f = Fake::default();
        (PresenceTracker::with(f.clone(), clock), f)
    }
    fn elapsed(a: &Activity) -> u64 { clock() - a.start_ms }

    #[test]
    fn launcher_zeit_laeuft_ohne_version() {
        let (mut t, _f) = tracker();
        t.start();
        advance(5000);
        let a = t.current().unwrap();
        assert_eq!(a.details, None);
        assert_eq!(elapsed(&a), 5000);
    }

    #[test]
    fn spiel_pausiert_launcher_und_zeigt_version() {
        let (mut t, f) = tracker();
        t.start();
        advance(5000);
        t.instance_started("a", "26.3");
        advance(2000);
        let a = t.current().unwrap();
        assert_eq!(a.details.as_deref(), Some("Version 26.3"));
        assert_eq!(elapsed(&a), 2000); // Instanz startet bei 0
        assert_eq!(f.0.borrow().len(), 2);
        t.instance_ended("a");
        advance(1000);
        let a = t.current().unwrap();
        assert_eq!(a.details, None);
        assert_eq!(elapsed(&a), 6000); // 5 s vor dem Spiel + 1 s danach, die 2 s im Spiel zählen nicht
    }

    #[test]
    fn instanz_zeit_geht_weiter() {
        let (mut t, _f) = tracker();
        t.start();
        t.instance_started("a", "26.3");
        advance(3000);
        t.instance_ended("a");
        advance(10_000);
        t.instance_started("a", "26.3");
        advance(1000);
        assert_eq!(elapsed(&t.current().unwrap()), 4000);
    }

    #[test]
    fn mehrere_instanzen_zeigt_die_zuletzt_gestartete() {
        let (mut t, _f) = tracker();
        t.start();
        t.instance_started("a", "1.21");
        advance(1000);
        t.instance_started("b", "26.3");
        advance(500);
        assert_eq!(t.current().unwrap().details.as_deref(), Some("Version 26.3"));
        t.instance_ended("b");
        let a = t.current().unwrap();
        assert_eq!(a.details.as_deref(), Some("Version 1.21"));
        assert_eq!(elapsed(&a), 1500);
        t.instance_ended("a");
        assert_eq!(t.current().unwrap().details, None);
    }

    #[test]
    fn doppelter_start_und_unbekanntes_ende_sind_harmlos() {
        let (mut t, f) = tracker();
        t.start();
        t.instance_started("a", "26.3");
        let n = f.0.borrow().len();
        t.instance_started("a", "26.3");
        t.instance_ended("x");
        assert_eq!(f.0.borrow().len(), n);
    }

    #[test]
    fn ungueltige_client_id_startet_nichts() {
        let p = DiscordPresence::new("", "logo");
        assert!(p.tx.is_none());
        let p = DiscordPresence::new("abc123", "logo");
        assert!(p.tx.is_none());
    }
}
