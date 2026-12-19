# CrafterClient Launcher – Rust-Port (Etappe 1)

Reines Rust (eframe/egui), kein Electron, kein Node. Nutzt dieselben Dateien wie die Electron-Version
(`%APPDATA%\crafter-launcher\settings.json`, `instances.json`, `%APPDATA%\.crafterclient\…`),
bestehende Instanzen und Einstellungen funktionieren also weiter.

Bauen (Windows): `cargo build --release` → `target\release\crafter-launcher.exe`
(Rust ab 1.80 empfohlen: https://rustup.rs)

## Stand

| Electron-Modul                         | Rust                    | Stand |
|----------------------------------------|-------------------------|-------|
| config, util (Download, SHA-1, Pool)   | config.rs, util.rs      | fertig |
| mojang, fabric, java                   | mojang/fabric/java.rs   | fertig |
| profile (Regeln, Libs, Argumente, UUID)| profile.rs              | fertig, gegen Node getestet |
| modrinth (nur Fabric API)              | modrinth.rs             | Teil |
| launch (Start, Queue, Playtime)        | launch.rs, app.rs       | fertig (offline) |
| instances + Gruppen                    | instances.rs            | fertig |
| settings, news                         | settings.rs, news.rs    | fertig |
| UI: Look wie Electron (Sidebar, Titelleiste, 12 Themes, Sterne/Matrix/Gitter, Schriften) | app.rs, theme.rs, fx.rs, ui.rs | fertig |
| UI: Spielen, Instanzen (Gruppen, Suche, Sortierung), Optionen, News | app.rs | fertig |
| UI: Quick Start (Welten), Skins, Cosmetics | – | Etappe 3–5 |
| msauth (Browser-PKCE + Gerätecode), tokens (DPAPI), accounts, Online-Start | msauth.rs, tokens.rs, accounts.rs, app.rs | fertig |
| mcservices (Mojang-Capes setzen) | mcservices.rs, capes.rs | fertig |
| cosmetics (Capes: Bibliothek, GIF/WebP-Umwandlung, offizielle Capes, Regeln), UI | cosmetics.rs, cosmetics_ui.rs | fertig |
| wings, wingmodel (Java- und Bedrock-Modelle, Molang/Keyframe-Animation, animierte Texturen), UI Wings-Tab | wings.rs, wingmodel.rs, wings_ui.rs | fertig |
| pets, head | – | im Original auch noch leer |
| skins (Speicher, kompatibel zu skins.json), defaultskins, skinsearch, mcservices (Upload), authlib, skinserver | skinstore.rs, defaultskins.rs, skinsearch.rs, mcservices.rs, authlib.rs, skinserver.rs | fertig |
| skinmesh, skin3d (3D-Figur, Animationen) | skinmesh.rs, skin3d.rs | fertig (ohne Cape/Wings) |
| UI Skins: Bibliothek, Suche, Hinzufügen/Bearbeiten, Skin-Render auf der Startseite | skins_ui.rs, app.rs | fertig |
| modrinth (Suche/Installation), mods, modinfo, zipread, worlds, serverlist | – | Etappe 5 |
| discord (Rich Presence „Spielt CrafterClient“ mit Zeitnehmern) | discord.rs, app.rs | fertig |
| Themes/Aussehen, Markdown, Splash | –                   | Etappe 6 |

Bekannte Abweichungen: Auf der Startseite steht das Logo statt der 3D-Skin-Figur (kommt mit den Skins),
das Anmelde-Fenster im Launcher (statt Browser) gibt es nicht, der Instanzen-Tab hat noch kein Quick Start und keinen FILTER-Knopf.
Die Aussehen-Einstellungen liegen in `%APPDATA%\crafter-launcher\appearance.json` (Electron hatte sie im localStorage).

## Microsoft-Anmeldung
- Wie in Electron: Anmeldung im Browser (PKCE, Umleitung auf `http://localhost:<Port>`) oder mit Gerätecode.
  Die Azure-App braucht dafür die Umleitungs-URI `http://localhost` unter „Mobil- und Desktopanwendungen“.
- Der Refresh-Token wird mit der Windows-Kontoverschlüsselung (DPAPI) in `account-tokens-rs.json` abgelegt
  (die Datei der Electron-Version ist nicht kompatibel: einmal neu anmelden). `account.json` bleibt kompatibel.
- Beim Start mit aktivem Konto und eingeschaltetem Online-Modus wird online angemeldet, sonst startet das Spiel offline.

## Discord-Anzeige
- Solange der Launcher offen ist, zeigt Discord „CrafterClient“ mit einem Zeitnehmer (Launcher-Zeit).
- Beim Spielen steht die Minecraft-Version dabei, und es läuft der Zeitnehmer der Instanz (er geht dort weiter, wo die Instanz zuletzt aufgehört hat). Die Launcher-Zeit ist währenddessen pausiert und läuft nach dem Beenden weiter.
- Laufen mehrere Instanzen, zeigt Discord die zuletzt gestartete; endet sie, die davor gestartete.
- Einrichtung (einmalig, ist für die vorhandene Client-ID schon erledigt): discord.com/developers/applications → Anwendung „CrafterClient“ → Application ID in `config.rs` bei `DISCORD_CLIENT_ID`, unter Rich Presence → Art Assets `assets\logo.png` als „logo“ hochladen (muss zu `DISCORD_LOGO_KEY` passen).
- Discord muss auf demselben PC laufen; sonst passiert einfach nichts (der Launcher versucht es alle 15 s erneut). In Discord muss unter Einstellungen → Aktivitätsprivatsphäre „Aktivitätsstatus als Statusmeldung anzeigen“ an sein.
- Code: `discord.rs` (Verbindung über die Discord-Pipe, ohne zusätzliche Bibliothek, und `PresenceTracker` mit den Zeitnehmern), Einbindung in `app.rs` (Start/Ende einer Instanz).

## Namensschild auf der Startseite
Über dem Kopf der Skin-Figur hängt ein Namensschild im Minecraft-Stil (weiße Pixel-Schrift auf halbdurchsichtigem schwarzem Kasten,
dein Logo klein davor, Name in Originalschreibweise). Es ist Teil der 3D-Szene und dreht sich mit, wenn du die Figur drehst oder sie sich bewegt;
von hinten ist der Text trotzdem lesbar. Ohne Konto steht dort „Anmelden“ (anklickbar). Die Schrift ist aus Monocraft (OFL) als
Pixel-Bitmap in `mcfont.rs` abgelegt, das Schild selbst baut `mctag.rs`; Größe/Deckkraft: `UNIT` und `BG_ALPHA` dort, Abstand zum Kopf: `GAP` in `skin3d.rs`.

## Einstellungen
Alle Einstellungen (Arbeitsspeicher 2–16 GB, CrafterClient-Datei, Spielername, Online-Modus …) werden automatisch gespeichert,
sobald du sie änderst (beim Ziehen des Reglers erst nach dem Loslassen).

Unter „Aussehen → Schrift“ gibt es drei Schriften, untereinander aufgelistet: Pixel (Standard, Jersey 10 / Silkscreen),
Modern (Inter) und Minecraft. Die Minecraft-Schrift ist **Monocraft** (SIL Open Font License, Lizenztext in
`assets/fonts/LICENSE-Monocraft-OFL.txt`), eine freie Nachbildung der Minecraft-Schrift. Die Original-Schrift von Mojang ist
urheberrechtlich geschützt und darf nicht mitgeliefert werden. Gespeichert wird die Auswahl in `appearance.json` (`font`: `pixel`, `modern` oder `minecraft`).

## Skins
- Bibliothek in `%APPDATA%\.crafterclient\skins` (gleiche `skins.json` wie Electron/CrafterClient). PNGs, die du dort hineinlegst, werden übernommen.
- Wahl eines Skins lädt ihn zum Microsoft-Konto hoch (wenn „Skin hochladen“ an ist), damit alle Spieler ihn sehen.
- Offline (ohne Konto) zeigt ein lokaler Skin-Server + authlib-injector den gewählten Skin im Spiel (jede Instanz).
- Standard-Skins werden aus der Minecraft-Jar gelesen, sobald du einmal gestartet hast.
- Die 3D-Figur wird von einem eigenen Software-Rasterizer mit Tiefenpuffer und 2x/3x-Supersampling gezeichnet (keine Sortierfehler, glatte Kanten, Cape am Rücken).
- Mojang-Capes werden pro Konto zwischengespeichert (`account-capes`); im Fenster „Skin bearbeiten“ wählst du die aktive Cape.
- Der Sternen-Hintergrund wird mit Dithering vorgerechnet, damit keine Helligkeitsstufen (Ringe) sichtbar sind.

## Mosaicary-Katalog
Im Skin-Browser (Skins → SKINS DURCHSUCHEN) gibt es den Reiter KATALOG mit Skins von https://mosaicary.com, nach deren
Anleitung umgesetzt (`src/mosaicary.rs`): Liste mit `per=24&size=64`, weitere Seiten über `next`, Suche nach 300 ms Pause,
Filter (Armstil, Kategorie, Sortierung), Tags, Listenbild `picture` (nie die Skin-Datei), Download der PNG erst bei
„VERWENDEN“/„HINZUFÜGEN“, Zwischenspeicher für Bilder (dauerhaft) und Listen (60 s), `User-Agent` und der Mosaicary-Banner
als Namensnennung. **Trage in `mosaicary.rs` bei `USER_AGENT` deine eigene Adresse ein.**

## Cosmetics
- Cape-Bibliothek in `%APPDATA%\.crafterclient\cosmetics\capes` (gleiche `library.json` wie der CrafterClient).
- Upload von PNG (Streifen), GIF und WebP (+ .mcmeta) wird nach den Regeln des Clients geprüft und in einen PNG-Streifen umgerechnet
  (Breite Vielfaches von 64, höchstens 60 Bilder, Pixelbudget für Animationen). Tempo wird erkannt und lässt sich in FPS-Schritten ändern.
- Offizielle Capes werden aus der `capes.json` (CAPES_URL) abgeglichen und sind nicht änderbar.
- Eine gewählte Client-Cape wird an der 3D-Figur (Startseite, Skins, Cosmetics) animiert gezeigt und überschreibt die Mojang-Cape.

## Wings
- Bibliothek in `%APPDATA%\.crafterclient\cosmetics\wings` (gleiche `library.json` wie Electron/CrafterClient, ein Ordner je Wings; alte Einträge ohne Ordner werden verschoben, unbekannte Felder und `animFile` bleiben erhalten).
- Modelle: Java (`.json`, Blockbench „Java Block/Item“) und Bedrock/GeckoLib (`.geo.json`) mit Player-Referenz-Erkennung; Textur PNG/WebP, animiert als Streifen (+ `.mcmeta`); optional Animation (`.anim.json`, Molang und Keyframes inkl. Catmull-Rom) und Beschreibung (`.gek.json`).
- Hochladen per Dialog oder Drag & Drop (alle Dateien zusammen), Tempo in FPS-Schritten, Bearbeiten/Löschen, Karten mit Standbild (lebhaftestes Bild) und Live-Vorschau unter der Maus.
- Die gewählten Wings erscheinen an der 3D-Figur auf Startseite, Skins und Cosmetics (Flügelschlag nur bei eingeschalteter Animation). Breite Flügel rücken die Kamera zurück.
- Abweichung: Neu hochgeladene Wings werden wie bei den Capes gleich ausgewählt.
