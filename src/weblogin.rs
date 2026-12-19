//! Eigenes Anmelde-Fenster („Launcher-Browser“) für die Microsoft-Anmeldung.
//!
//! Der Launcher startet sich dafür selbst noch einmal mit `--ms-login <Adresse>`. Dieser Prozess zeigt nur die
//! Anmeldeseite in einem WebView2-Fenster. Der Launcher selbst nimmt den Code wie bisher über die lokale
//! Umleitung entgegen und schließt das Fenster danach. Beendet sich der Prozess mit Code 3, ist das Fenster
//! nicht verfügbar (z. B. WebView2 fehlt) und der Launcher öffnet stattdessen den Standard-Browser.

/// Exit-Code: Fenster konnte nicht geöffnet werden.
pub const UNAVAILABLE: i32 = 3;

/// Position und Größe des Launcher-Fensters in Bildschirm-Pixeln (x, y, Breite, Höhe).
/// Wird vom Launcher laufend aktualisiert, damit sich das Anmelde-Fenster mittig darüber öffnet.
pub static LAUNCHER_RECT: std::sync::Mutex<Option<[i32; 4]>> = std::sync::Mutex::new(None);

#[cfg(windows)]
pub fn run(url: &str, center: Option<[i32; 4]>) -> ! {
    use tao::dpi::{LogicalSize, PhysicalPosition};
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::window::{Icon, WindowBuilder};
    use wry::WebViewBuilder;

    let event_loop = EventLoop::new();
    let mut wb = WindowBuilder::new()
        .with_title("CrafterClient – Microsoft-Anmeldung")
        .with_inner_size(LogicalSize::new(520.0, 720.0))
        .with_min_inner_size(LogicalSize::new(400.0, 520.0))
        .with_visible(false); // erst nach dem Zentrieren zeigen
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/app-icon.png")) {
        let img = img.to_rgba8();
        let (w, h) = (img.width(), img.height());
        if let Ok(i) = Icon::from_rgba(img.into_raw(), w, h) { wb = wb.with_window_icon(Some(i)); }
    }
    let Ok(window) = wb.build(&event_loop) else { std::process::exit(UNAVAILABLE) };
    // mittig vom Launcher öffnen
    if let Some([x, y, w, h]) = center {
        let sz = window.outer_size();
        window.set_outer_position(PhysicalPosition::new(x + (w - sz.width as i32) / 2, y + (h - sz.height as i32) / 2));
    }
    window.set_visible(true);
    window.set_focus();
    // incognito: keine gespeicherte Microsoft-Sitzung, so lässt sich auch ein zweites Konto anmelden
    let Ok(webview) = WebViewBuilder::new(&window).with_url(url).with_incognito(true).build() else { std::process::exit(UNAVAILABLE) };
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = &webview;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event { *flow = ControlFlow::Exit; }
    });
}

#[cfg(not(windows))]
pub fn run(_url: &str, _center: Option<[i32; 4]>) -> ! { std::process::exit(UNAVAILABLE) }
