pub const BRAND_NAME: &str = "Kosha";
pub const SUBTITLE: &str = "Multiple Clipboard";
pub const APP_NAME: &str = "Kosha - Multiple Clipboard";
pub const AUTHOR: &str = "AndaruStudio";
pub const VERSION: &str = "2.2.1";
pub const WEBSITE_URL: &str = "https://lynk.id/andarustudio";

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
