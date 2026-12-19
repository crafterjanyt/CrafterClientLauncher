//! Quick Start: die zuletzt gespielten Welten und Server über alle Instanzen (Port von „Weiter spielen“ in src/instances.js).
//! Liegt oben auf der Instanzen-Seite, ist einklappbar und zeigt höchstens 8 Einträge. Server tauchen erst auf, wenn man sie einmal
//! über den Launcher gestartet hat (servers.dat enthält keine Zeitangaben, der Launcher merkt sich das in crafter-recent.json).
use super::*;
use crate::content;

/// Eine Karte: Welt (Einzelspieler) oder Server
#[derive(Clone)]
pub struct RecentItem {
    pub server: bool,
    pub inst_id: String,
    pub inst_name: String,
    pub name: String,
    /// Weltordner (Welt) bzw. Adresse (Server)
    pub target: String,
    /// Spielmodus (nur Welten), z. B. „Kreativmodus“
    pub mode: String,
    pub last: u64,
    /// Schlüssel des Symbols im Bild-Cache (falls es eins gibt)
    pub icon: Option<String>,
}

/// „vor 5 Tagen“, „letzte Woche“ … wie `Intl.RelativeTimeFormat('de', { numeric: 'auto' })` im Original
pub fn rel_de(ts_ms: u64) -> String {
    if ts_ms == 0 { return "nie".into(); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    rel_de_at(now, ts_ms)
}

fn rel_de_at(now_ms: u64, ts_ms: u64) -> String {
    let sec = now_ms.saturating_sub(ts_ms) / 1000;
    let n = |size: u64| sec / size;
    if sec >= 31_536_000 { let k = n(31_536_000); return if k == 1 { "letztes Jahr".into() } else { format!("vor {k} Jahren") }; }
    if sec >= 2_592_000 { let k = n(2_592_000); return if k == 1 { "letzten Monat".into() } else { format!("vor {k} Monaten") }; }
    if sec >= 604_800 { let k = n(604_800); return if k == 1 { "letzte Woche".into() } else { format!("vor {k} Wochen") }; }
    if sec >= 86_400 { let k = n(86_400); return match k { 1 => "gestern".into(), 2 => "vorgestern".into(), _ => format!("vor {k} Tagen") }; }
    if sec >= 3600 { let k = n(3600); return if k == 1 { "vor 1 Stunde".into() } else { format!("vor {k} Stunden") }; }
    if sec >= 60 { let k = n(60); return if k == 1 { "vor 1 Minute".into() } else { format!("vor {k} Minuten") }; }
    "gerade eben".into()
}

/// Liest Welten und Server aller Instanzen (läuft im Hintergrund). Die Symbole der angezeigten Einträge gehen direkt als Bild an die App.
fn gather(insts: Vec<(String, String, std::path::PathBuf)>, tx: &Sender<Msg>) -> Vec<RecentItem> {
    let mut raw: Vec<(RecentItem, Option<Vec<u8>>, std::path::PathBuf)> = vec![];
    for (id, name, dir) in &insts {
        let saves = dir.join("saves");
        for w in content::list_worlds(&saves) {
            raw.push((RecentItem {
                server: false, inst_id: id.clone(), inst_name: name.clone(), name: w.name.clone(), target: w.folder.clone(),
                mode: super::detail_ui::mode_label(&w).to_string(), last: w.last_played, icon: None,
            }, None, saves.clone()));
        }
        let stamps = content::read_recent(dir);
        for s in content::read_servers(dir) {
            let Some(&last) = stamps.get(&s.ip) else { continue }; // nur Server, die über den Launcher gestartet wurden
            raw.push((RecentItem {
                server: true, inst_id: id.clone(), inst_name: name.clone(), name: s.name, target: s.ip, mode: String::new(), last, icon: None,
            }, s.icon, saves.clone()));
        }
    }
    raw.sort_by_key(|r| std::cmp::Reverse(r.0.last));
    raw.truncate(8);
    let mut out = vec![];
    for (mut item, icon, saves) in raw {
        let bytes = if item.server { icon } else { content::world_icon(&saves, &item.target) };
        if let Some(img) = bytes.and_then(|b| super::hub_ui::decode_small(&b)) {
            let key = format!("qs:{}:{}:{}", if item.server { "s" } else { "w" }, item.inst_id, item.target);
            let _ = tx.send(Msg::Img(key.clone(), Some(img)));
            item.icon = Some(key);
        }
        out.push(item);
    }
    out
}

impl App {
    /// Liste im Hintergrund neu einlesen (höchstens ein Lauf gleichzeitig)
    pub(super) fn refresh_recent(&mut self, ctx: &egui::Context) {
        if self.recent_loading { return; }
        self.recent_loading = true;
        let insts: Vec<(String, String, std::path::PathBuf)> = self.store.data.list.iter()
            .filter_map(|i| self.store.dir(&i.id).ok().map(|d| (i.id.clone(), i.name.clone(), d))).collect();
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let items = gather(insts, &tx);
            let _ = tx.send(Msg::Recent(items));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_recent(&mut self, ctx: &egui::Context, items: Vec<RecentItem>) {
        self.recent = items;
        self.recent_loading = false;
        self.recent_at = Some(Instant::now());
        self.start_pings(ctx);
    }

    /// Status der Server im Hintergrund abfragen (höchstens alle 30 Sekunden je Server)
    fn start_pings(&mut self, ctx: &egui::Context) {
        let ips: HashSet<String> = self.recent.iter().filter(|r| r.server).map(|r| r.target.clone()).collect();
        for ip in ips {
            let fresh = self.pings.get(&ip).map(|p| p.1.elapsed() < Duration::from_secs(30)).unwrap_or(false);
            if fresh || self.pinging.contains(&ip) { continue; }
            self.pinging.insert(ip.clone());
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = content::ping(&ip);
                let _ = tx.send(Msg::Ping(ip, r));
                ctx.request_repaint();
            });
        }
    }

    /// Zeichnet „Quick Start“ samt Trennlinie. Gibt zurück, was gestartet werden soll: (Instanz, ist Server, Weltordner bzw. Adresse).
    pub(super) fn quick_start(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<(String, bool, String)> {
        let pal = self.pal.clone();
        let mut play = None;
        ui.horizontal(|ui| {
            let r = ui.add(egui::Label::new(RichText::new("Quick Start").font(body(30.0)).color(pal.text)).sense(Sense::click()));
            let (ir, iresp) = ui.allocate_exact_size(vec2(24.0, 30.0), Sense::click());
            ui::icon(ui.painter(), if self.quick_open { Icon::Up } else { Icon::Down }, Rect::from_center_size(ir.center(), vec2(16.0, 16.0)), pal.text2);
            let r = r.on_hover_cursor(CursorIcon::PointingHand);
            let iresp = iresp.on_hover_cursor(CursorIcon::PointingHand);
            if r.clicked() || iresp.clicked() { self.quick_open = !self.quick_open; }
        });
        ui.add_space(10.0);
        if self.quick_open {
            if self.recent.is_empty() {
                ui.label(RichText::new("Hier erscheinen deine zuletzt gespielten Welten und Server.").font(body(17.0)).color(pal.muted));
            } else {
                let items = self.recent.clone();
                let gap = 12.0;
                let cols = if ui.available_width() >= 760.0 { 2 } else { 1 };
                let cw = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
                for row in items.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for it in row {
                            if let Some(p) = self.recent_card(ui, ctx, &pal, it, cw) { play = Some(p); }
                        }
                    });
                    ui.add_space(4.0);
                }
            }
        }
        ui.add_space(14.0);
        let (_, line) = ui.allocate_space(vec2(ui.available_width(), 1.0));
        ui.painter().rect_filled(line, 0.0, pal.line());
        ui.add_space(18.0);
        play
    }

    fn recent_card(&self, ui: &mut egui::Ui, ctx: &egui::Context, pal: &Palette, it: &RecentItem, w: f32) -> Option<(String, bool, String)> {
        let h = 74.0;
        let (rect, _) = ui.allocate_exact_size(vec2(w - 0.5, h), Sense::hover());
        let p = ui.painter();
        p.rect(rect, Rounding::same(12.0), pal.card(), Stroke::new(1.0_f32, pal.line()));

        // Symbol der Welt bzw. des Servers
        let ib = Rect::from_min_size(rect.left_top() + vec2(9.0, 9.0), vec2(56.0, 56.0));
        match it.icon.as_deref().and_then(|k| self.img(ctx, k)) {
            Some(tex) => { p.image(tex, ib, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            None => {
                p.rect(ib, Rounding::same(10.0), pal.ov(0.05), Stroke::new(1.0_f32, pal.line()));
                ui::icon(p, Icon::Cube, ib.shrink(14.0), pal.muted);
            }
        }

        let running = self.running.contains(&it.inst_id);
        let en = !(running || self.busy(&it.inst_id));
        let bw = 130.0;
        let pb = Rect::from_min_size(pos2(rect.right() - 14.0 - bw, rect.center().y - 20.0), vec2(bw, 40.0));
        let tx = ib.right() + 14.0;
        let status_w = if rect.width() >= 560.0 { 168.0 } else { 0.0 };
        let text_w = (pb.left() - 14.0 - status_w - tx).max(60.0);

        // Name, darunter „Instanz · vor 5 Tagen“
        let tp = p.with_clip_rect(Rect::from_min_size(pos2(tx, rect.top()), vec2(text_w, h)));
        let name_g = p.layout_no_wrap(it.name.clone(), body(22.0), pal.text);
        let nw = name_g.size().x;
        tp.galley(pos2(tx, rect.top() + 22.0 - name_g.size().y / 2.0), name_g, pal.text);
        let ping = if it.server { self.pings.get(&it.target).map(|x| x.0) } else { None };
        let tag = if it.server { match ping { Some(Some(_)) => "Online", Some(None) => "Offline", None => "Server" } } else { "Einzelspieler" };
        let tx2 = tx + nw + 12.0;
        ui::icon(&tp, if it.server { Icon::Globe } else { Icon::Person }, Rect::from_center_size(pos2(tx2 + 7.0, rect.top() + 24.0), vec2(14.0, 14.0)), pal.muted);
        tp.text(pos2(tx2 + 20.0, rect.top() + 24.0), Align2::LEFT_CENTER, tag, body(16.0), pal.muted);
        tp.text(pos2(tx, rect.top() + 50.0), Align2::LEFT_CENTER, format!("{} · {}", it.inst_name, rel_de(it.last)), body(16.0), pal.muted);

        // Mitte rechts: Spielmodus bzw. Spielerzahl des Servers
        if status_w > 0.0 {
            let sx = pb.left() - 14.0;
            let sp = p.with_clip_rect(Rect::from_min_max(pos2(sx - status_w, rect.top()), pos2(sx, rect.bottom())));
            let status: Option<(Icon, String)> = if it.server {
                match ping {
                    Some(Some((n, m))) => Some((Icon::Person, format!("{n} / {m}"))),
                    Some(None) => Some((Icon::Ban, "Server nicht erreichbar".into())),
                    None => None,
                }
            } else if it.mode.is_empty() { None } else { Some((Icon::Layers, it.mode.clone())) };
            if let Some((ic, t)) = status {
                let g = p.layout_no_wrap(t, body(17.0), pal.muted);
                let gx = sx - g.size().x;
                sp.galley(pos2(gx, rect.center().y - g.size().y / 2.0), g, pal.muted);
                ui::icon(&sp, ic, Rect::from_center_size(pos2(gx - 16.0, rect.center().y), vec2(15.0, 15.0)), pal.muted);
            }
        }

        // Spielen
        let resp = ui.interact(pb, ui.id().with(("quick", &it.inst_id, &it.target, it.server)), if en { Sense::click() } else { Sense::hover() });
        p.rect_filled(pb, Rounding::same(7.0), if !en { pal.pill } else if resp.hovered() { pal.green_hover } else { pal.green });
        if en { resp.clone().on_hover_cursor(CursorIcon::PointingHand); }
        ui::icon(p, Icon::Play, Rect::from_center_size(pb.left_center() + vec2(20.0, 0.0), vec2(14.0, 14.0)), Color32::WHITE);
        p.text(pb.center() + vec2(14.0, 0.0), Align2::CENTER_CENTER, if running { "LÄUFT" } else { "SPIELEN" }, display_bold(13.0), Color32::WHITE);
        if resp.clicked() { return Some((it.inst_id.clone(), it.server, it.target.clone())); }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_zeit_auf_deutsch() {
        let now = 1_000_000_000_000u64;
        let ago = |s: u64| rel_de_at(now, now - s * 1000);
        assert_eq!(ago(10), "gerade eben");
        assert_eq!(ago(5 * 60), "vor 5 Minuten");
        assert_eq!(ago(3 * 3600), "vor 3 Stunden");
        assert_eq!(ago(86_400), "gestern");
        assert_eq!(ago(5 * 86_400), "vor 5 Tagen");
        assert_eq!(ago(8 * 86_400), "letzte Woche");
        assert_eq!(ago(21 * 86_400), "vor 3 Wochen");
        assert_eq!(ago(45 * 86_400), "letzten Monat");
        assert_eq!(rel_de(0), "nie");
    }
}
