pub const BRAND_NAME: &str = "Kosha";
pub const SUBTITLE: &str = "Multiple Clipboard";
pub const APP_NAME: &str = "Kosha - Multiple Clipboard";
pub const AUTHOR: &str = "AndaruStudio";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const WEBSITE_URL: &str = "https://andarustudio.github.io";
pub const CONFIG_FILENAME: &str = "kosha-config.json";
pub const IPC_TOKEN_ENV: &str = "KOSHA_IPC_TOKEN";

pub const AUTOSTART_NAME: &str = "KoshaClipboardByAndaruStudio";
pub const LEGACY_AUTOSTART_NAMES: &[&str] =
    &["MultipleClipboardByAndarustudio", "SpecialCopyPaste"];

pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\KoshaClipboardByAndaruStudio_Mutex";
pub const DAEMON_WND_TITLE: &str = "KoshaDaemonControlWnd";
pub const DAEMON_WND_CLASS: &str = "KoshaDaemonControlClass";

pub const APP_ICON_PNG_BYTES: &[u8] = include_bytes!("../assets/app-icon.png");
pub const LOGO_PNG_BYTES: &[u8] = include_bytes!("../assets/andarustudio-logo.png");

pub fn title_with_version() -> String {
    format!("{APP_NAME} v{VERSION}")
}
