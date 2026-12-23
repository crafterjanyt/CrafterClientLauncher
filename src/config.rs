//! Konstanten des Launchers (entspricht src/launcher/config.js).

pub const MC_VERSION: &str = "26.3";
pub const LAUNCHER_NAME: &str = "CrafterLauncher";
/// Kommt aus Cargo.toml (eine Stelle weniger, die man beim Release vergessen kann)
pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_JAVA_MAJOR: u32 = 25;
/// Application-(Client-)ID der Azure-App für die Microsoft-Anmeldung (Etappe 2).
#[allow(dead_code)]
pub const MS_CLIENT_ID: &str = "6900c474-9d9a-412e-ace2-45edd95b6d5a";
/// Discord Rich Presence: Application ID aus dem Discord Developer Portal (leer = Anzeige aus).
/// Der NAME der Discord-Anwendung ist der Text nach „Spielt“, das Bild kommt vom Asset DISCORD_LOGO_KEY.
pub const DISCORD_CLIENT_ID: &str = "1573623681039470743";
pub const DISCORD_LOGO_KEY: &str = "logo";
pub const NEWS_URL: &str =
    "https://raw.githubusercontent.com/crafterjanyt/crafter-news/main/news.json";
#[allow(dead_code)]
pub const CAPES_URL: &str =
    "https://raw.githubusercontent.com/crafterjanyt/crafter-news/main/capes.json";
#[allow(dead_code)]
pub const WINGS_URL: &str =
    "https://raw.githubusercontent.com/crafterjanyt/crafter-news/main/wings.json";
#[allow(dead_code)]
pub const SKINS_URL: &str =
    "https://raw.githubusercontent.com/crafterjanyt/crafter-news/main/skins.json";
