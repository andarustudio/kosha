use crate::app_info;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;

pub const VK_C: u32 = 0x43;
pub const VK_V: u32 = 0x56;
pub const VK_X: u32 = 0x58;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub modifiers: u32,
    pub key_code: u32,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            modifiers: 0,
            key_code: 0,
        }
    }
}

impl HotkeyBinding {
    pub fn new(modifiers: u32, key_code: u32) -> Self {
        Self {
            modifiers: Self::normalize_modifiers(modifiers),
            key_code,
        }
    }

    pub fn normalize_modifiers(modifiers: u32) -> u32 {
        modifiers & (MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN)
    }

    pub fn is_valid(&self) -> bool {
        if self.key_code == 0 || Self::is_modifier_only_vk(self.key_code) {
            return false;
        }
        let norm = Self::normalize_modifiers(self.modifiers);
        if norm == 0 {
            // Standalone function keys F1..F24 allowed without modifiers
            return (0x70..=0x87).contains(&self.key_code);
        }
        true
    }

    pub fn is_reserved_normal_copy_paste(&self) -> bool {
        let norm = Self::normalize_modifiers(self.modifiers);
        norm == MOD_CONTROL && matches!(self.key_code, VK_C | VK_V | VK_X)
    }

    pub fn equals_binding(&self, other: &HotkeyBinding) -> bool {
        Self::normalize_modifiers(self.modifiers) == Self::normalize_modifiers(other.modifiers)
            && self.key_code == other.key_code
    }

    pub fn format_display(&self) -> String {
        if self.key_code == 0 {
            return "(Belum diatur)".to_string();
        }
        let mut parts: Vec<String> = Vec::new();
        let norm = Self::normalize_modifiers(self.modifiers);
        if (norm & MOD_CONTROL) != 0 {
            parts.push("Ctrl".to_string());
        }
        if (norm & MOD_ALT) != 0 {
            parts.push("Alt".to_string());
        }
        if (norm & MOD_SHIFT) != 0 {
            parts.push("Shift".to_string());
        }
        if (norm & MOD_WIN) != 0 {
            parts.push("Win".to_string());
        }
        parts.push(Self::format_key_name(self.key_code));
        parts.join(" + ")
    }

    pub fn is_modifier_only_vk(vk: u32) -> bool {
        matches!(
            vk,
            0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
        )
    }

    pub fn format_key_name(vk: u32) -> String {
        if (0x41..=0x5A).contains(&vk) {
            return ((vk as u8) as char).to_string();
        }
        if (0x30..=0x39).contains(&vk) {
            return ((vk - 0x30) as u32).to_string();
        }
        if (0x60..=0x69).contains(&vk) {
            return format!("Num{}", vk - 0x60);
        }
        if (0x70..=0x87).contains(&vk) {
            return format!("F{}", vk - 0x70 + 1);
        }
        match vk {
            0x08 => "Backspace".to_string(),
            0x09 => "Tab".to_string(),
            0x0D => "Enter".to_string(),
            0x1B => "Esc".to_string(),
            0x20 => "Space".to_string(),
            0x21 => "PageUp".to_string(),
            0x22 => "PageDown".to_string(),
            0x23 => "End".to_string(),
            0x24 => "Home".to_string(),
            0x25 => "Left".to_string(),
            0x26 => "Up".to_string(),
            0x27 => "Right".to_string(),
            0x28 => "Down".to_string(),
            0x2D => "Insert".to_string(),
            0x2E => "Delete".to_string(),
            0xBA => ";".to_string(),
            0xBB => "=".to_string(),
            0xBC => ",".to_string(),
            0xBD => "-".to_string(),
            0xBE => ".".to_string(),
            0xBF => "/".to_string(),
            0xC0 => "`".to_string(),
            0xDB => "[".to_string(),
            0xDC => "\\".to_string(),
            0xDD => "]".to_string(),
            0xDE => "'".to_string(),
            _ => format!("VK_{vk:02X}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SlotPasteMode {
    #[default]
    FollowGlobal,
    PlainTextOnly,
    FullFormat,
}

impl SlotPasteMode {
    pub fn all() -> [SlotPasteMode; 3] {
        [
            SlotPasteMode::FollowGlobal,
            SlotPasteMode::PlainTextOnly,
            SlotPasteMode::FullFormat,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            SlotPasteMode::FollowGlobal => "Ikuti Global",
            SlotPasteMode::PlainTextOnly => "Teks Biasa Saja",
            SlotPasteMode::FullFormat => "Full Format",
        }
    }

    pub fn short_badge(self) -> Option<&'static str> {
        match self {
            SlotPasteMode::FollowGlobal => None,
            SlotPasteMode::PlainTextOnly => Some("Teks Saja"),
            SlotPasteMode::FullFormat => Some("Full Format"),
        }
    }

    pub fn resolve(self, global_plain_text_only: bool) -> bool {
        match self {
            SlotPasteMode::FollowGlobal => global_plain_text_only,
            SlotPasteMode::PlainTextOnly => true,
            SlotPasteMode::FullFormat => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SlotTextTransform {
    #[default]
    None,
    TrimWhitespace,
    SingleLine,
    Uppercase,
    Lowercase,
}

impl SlotTextTransform {
    pub fn all() -> [SlotTextTransform; 5] {
        [
            SlotTextTransform::None,
            SlotTextTransform::TrimWhitespace,
            SlotTextTransform::SingleLine,
            SlotTextTransform::Uppercase,
            SlotTextTransform::Lowercase,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            SlotTextTransform::None => "Tanpa Ubah",
            SlotTextTransform::TrimWhitespace => "Trim Spasi",
            SlotTextTransform::SingleLine => "1 Baris (PDF)",
            SlotTextTransform::Uppercase => "UPPER",
            SlotTextTransform::Lowercase => "lower",
        }
    }

    pub fn short_badge(self) -> Option<&'static str> {
        match self {
            SlotTextTransform::None => None,
            SlotTextTransform::TrimWhitespace => Some("Trim"),
            SlotTextTransform::SingleLine => Some("1 Baris"),
            SlotTextTransform::Uppercase => Some("UPPER"),
            SlotTextTransform::Lowercase => Some("lower"),
        }
    }

    pub fn apply(self, text: &str) -> String {
        match self {
            SlotTextTransform::None => text.to_string(),
            SlotTextTransform::TrimWhitespace => {
                if text.contains('\n') {
                    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();
                    lines.join("\r\n").trim().to_string()
                } else {
                    text.trim().to_string()
                }
            }
            SlotTextTransform::SingleLine => {
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            }
            SlotTextTransform::Uppercase => text.to_uppercase(),
            SlotTextTransform::Lowercase => text.to_lowercase(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotConfig {
    pub id: String,
    pub name: String,
    pub copy_hotkey: HotkeyBinding,
    pub paste_hotkey: HotkeyBinding,
    #[serde(default)]
    pub paste_mode: SlotPasteMode,
    #[serde(default)]
    pub text_transform: SlotTextTransform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_text: Option<String>,
}

impl SlotConfig {
    pub fn normalize(&mut self, index: usize) {
        if self.id.trim().is_empty() {
            self.id = format!("slot-{}", index + 1);
        }
        if self.name.trim().is_empty() {
            self.name = format!("Special {}", index + 1);
        }
        self.copy_hotkey.modifiers = HotkeyBinding::normalize_modifiers(self.copy_hotkey.modifiers);
        self.paste_hotkey.modifiers =
            HotkeyBinding::normalize_modifiers(self.paste_hotkey.modifiers);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloseAction {
    #[default]
    Ask,
    MinimizeToTray,
    ExitApp,
}

impl CloseAction {
    pub fn all() -> [CloseAction; 3] {
        [
            CloseAction::Ask,
            CloseAction::MinimizeToTray,
            CloseAction::ExitApp,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            CloseAction::Ask => "Tanyakan setiap kali",
            CloseAction::MinimizeToTray => "Masuk System Tray",
            CloseAction::ExitApp => "Tutup Aplikasi",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub auto_start: bool,
    pub start_minimized: bool,
    pub minimize_to_tray_on_close: bool,
    pub close_action: CloseAction,
    pub dark_mode: bool,
    pub paste_plain_text_only: bool,
    pub persist_slot_contents: bool,
    pub paste_restore_delay_ms: u32,
    pub auto_clear_minutes: u32,
    pub excluded_apps: Vec<String>,
    pub tray_flash_feedback: bool,
    pub audio_feedback: bool,
    pub max_slot_memory_mb: u32,
    pub compat_mode_enabled: bool,
    pub compat_shift_insert_apps: Vec<String>,
    pub compat_extra_restore_delay_ms: u32,
    pub slots: Vec<SlotConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auto_start: true,
            start_minimized: true,
            minimize_to_tray_on_close: true,
            close_action: CloseAction::Ask,
            dark_mode: false,
            paste_plain_text_only: false,
            persist_slot_contents: false,
            paste_restore_delay_ms: 120,
            auto_clear_minutes: 0,
            excluded_apps: vec![
                "keepass".to_string(),
                "keepassxc".to_string(),
                "bitwarden".to_string(),
                "1password".to_string(),
            ],
            tray_flash_feedback: true,
            audio_feedback: false,
            max_slot_memory_mb: 32,
            compat_mode_enabled: true,
            compat_shift_insert_apps: vec![
                "windowsterminal".to_string(),
                "cmd".to_string(),
                "powershell".to_string(),
                "pwsh".to_string(),
                "conhost".to_string(),
                "mintty".to_string(),
                "putty".to_string(),
                "mstsc".to_string(),
                "vmconnect".to_string(),
                "vmware".to_string(),
            ],
            compat_extra_restore_delay_ms: 180,
            slots: vec![
                SlotConfig {
                    id: "slot-1".to_string(),
                    name: "Special 1".to_string(),
                    copy_hotkey: HotkeyBinding::new(MOD_CONTROL | MOD_SHIFT, VK_C),
                    paste_hotkey: HotkeyBinding::new(MOD_CONTROL | MOD_SHIFT, VK_V),
                    paste_mode: SlotPasteMode::FollowGlobal,
                    text_transform: SlotTextTransform::None,
                    saved_text: None,
                },
                SlotConfig {
                    id: "slot-2".to_string(),
                    name: "Special 2".to_string(),
                    copy_hotkey: HotkeyBinding::new(MOD_CONTROL | MOD_ALT, VK_C),
                    paste_hotkey: HotkeyBinding::new(MOD_CONTROL | MOD_ALT, VK_V),
                    paste_mode: SlotPasteMode::FollowGlobal,
                    text_transform: SlotTextTransform::None,
                    saved_text: None,
                },
            ],
        }
    }
}

pub fn normalize_process_name(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    let stem = trimmed.strip_suffix(".exe").unwrap_or(&trimmed);
    stem.trim().to_string()
}

fn normalize_excluded_list(items: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in items {
        let norm = normalize_process_name(item);
        if !norm.is_empty() && !out.contains(&norm) {
            out.push(norm);
        }
    }
    out
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        self.paste_restore_delay_ms = self.paste_restore_delay_ms.clamp(30, 1000);
        self.auto_clear_minutes = self.auto_clear_minutes.min(1440);
        self.excluded_apps = normalize_excluded_list(&self.excluded_apps);
        self.max_slot_memory_mb = self.max_slot_memory_mb.min(256);
        self.compat_shift_insert_apps = normalize_excluded_list(&self.compat_shift_insert_apps);
        self.compat_extra_restore_delay_ms = self.compat_extra_restore_delay_ms.min(1000);
        if self.slots.is_empty() {
            self.slots = Self::default().slots;
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            slot.normalize(i);
            if !self.persist_slot_contents {
                slot.saved_text = None;
            }
        }
    }

    pub fn is_process_excluded(&self, process_name: &str) -> bool {
        let norm = normalize_process_name(process_name);
        if norm.is_empty() {
            return false;
        }
        self.excluded_apps.iter().any(|entry| entry == &norm)
    }

    pub fn is_shift_insert_compat_app(&self, process_name: &str) -> bool {
        let norm = normalize_process_name(process_name);
        if norm.is_empty() {
            return false;
        }
        self.compat_shift_insert_apps
            .iter()
            .any(|entry| entry == &norm)
    }

    pub fn parse_excluded_apps_csv(raw: &str) -> Vec<String> {
        let parts: Vec<String> = raw.split(',').map(|s| s.to_string()).collect();
        normalize_excluded_list(&parts)
    }

    pub fn format_excluded_apps_csv(&self) -> String {
        self.excluded_apps.join(", ")
    }

    pub fn format_compat_apps_csv(&self) -> String {
        self.compat_shift_insert_apps.join(", ")
    }

    pub fn portable_config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(app_info::CONFIG_FILENAME)))
            .unwrap_or_else(|| PathBuf::from(app_info::CONFIG_FILENAME))
    }

    pub fn appdata_config_path() -> Option<PathBuf> {
        let appdata = std::env::var("APPDATA").ok()?;
        let trimmed = appdata.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(
            PathBuf::from(trimmed)
                .join("AndaruStudio")
                .join("Kosha")
                .join(app_info::CONFIG_FILENAME),
        )
    }

    pub fn can_write_portable_dir() -> bool {
        let portable = Self::portable_config_path();
        if portable.is_file() {
            return true;
        }
        if let Some(dir) = portable.parent() {
            let probe = dir.join(".kosha_write_probe");
            if std::fs::write(&probe, b"").is_ok() {
                let _ = std::fs::remove_file(&probe);
                return true;
            }
        }
        false
    }

    pub fn is_portable_active() -> bool {
        Self::portable_config_path().is_file()
    }

    pub fn config_path() -> PathBuf {
        let portable = Self::portable_config_path();
        if portable.is_file() {
            return portable;
        }
        if Self::can_write_portable_dir() {
            return portable;
        }
        Self::appdata_config_path().unwrap_or(portable)
    }

    pub fn config_dir() -> PathBuf {
        Self::config_path()
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn prev_appdata_config_path() -> Option<PathBuf> {
        let appdata = std::env::var("APPDATA").ok()?;
        let trimmed = appdata.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(
            PathBuf::from(trimmed)
                .join("KoshaByAndaruStudio")
                .join("config.json"),
        )
    }

    fn prev_generic_portable_path() -> Option<PathBuf> {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("config.json")))
    }

    fn legacy_config_path() -> Option<PathBuf> {
        let appdata = std::env::var("APPDATA").ok()?;
        if appdata.trim().is_empty() {
            return None;
        }
        Some(
            PathBuf::from(appdata)
                .join("MultipleClipboardByAndarustudio")
                .join("config.json"),
        )
    }

    pub fn load() -> Self {
        let portable = Self::portable_config_path();
        if portable.is_file() {
            return Self::load_from(&portable);
        }

        if let Some(appdata_path) = Self::appdata_config_path() {
            if appdata_path.is_file() {
                return Self::load_from(&appdata_path);
            }
        }

        let target_save = Self::config_path();

        // Migrate previous Kosha config (%APPDATA%\KoshaByAndaruStudio\config.json)
        if let Some(prev_appdata) = Self::prev_appdata_config_path() {
            if prev_appdata.is_file() {
                if let Ok(text) = std::fs::read_to_string(&prev_appdata) {
                    if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                        cfg.sanitize();
                        let _ = cfg.save_to(&target_save);
                        return cfg;
                    }
                }
            }
        }

        // Migrate generic <exe_dir>\config.json ONLY if it clearly belongs to Kosha ("slots" key present)
        if let Some(prev_generic) = Self::prev_generic_portable_path() {
            if prev_generic.is_file() {
                if let Ok(text) = std::fs::read_to_string(&prev_generic) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) {
                        if val.get("slots").is_some() {
                            if let Ok(mut cfg) = serde_json::from_value::<AppConfig>(val) {
                                cfg.sanitize();
                                let _ = cfg.save_to(&target_save);
                                return cfg;
                            }
                        }
                    }
                }
            }
        }

        if let Some(legacy_path) = Self::legacy_config_path() {
            if legacy_path.is_file() {
                if let Some(mut migrated) = try_migrate_legacy_config(&legacy_path) {
                    migrated.sanitize();
                    let _ = migrated.save_to(&target_save);
                    return migrated;
                }
            }
        }

        let mut def = AppConfig::default();
        def.sanitize();
        let _ = def.save_to(&target_save);
        def
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&text) {
                cfg.sanitize();
                return cfg;
            }
        }
        let mut def = AppConfig::default();
        def.sanitize();
        let _ = def.save_to(path);
        def
    }

    pub fn import_from(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("Gagal membaca file config: {e}"))?;
        let mut cfg = serde_json::from_str::<AppConfig>(&text)
            .map_err(|e| format!("Format JSON konfigurasi tidak valid: {e}"))?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn set_portable_mode(&self, enable: bool) -> Result<PathBuf, String> {
        let portable = Self::portable_config_path();
        if enable {
            self.save_to(&portable)?;
            Ok(portable)
        } else {
            let appdata = Self::appdata_config_path()
                .ok_or_else(|| "Folder %APPDATA% tidak tersedia.".to_string())?;
            self.save_to(&appdata)?;
            if portable.is_file() {
                std::fs::remove_file(&portable)
                    .map_err(|e| format!("Gagal menghapus config portable: {e}"))?;
            }
            Ok(appdata)
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let target = Self::config_path();
        match self.save_to(&target) {
            Ok(()) => Ok(()),
            Err(first_err) => {
                if let Some(appdata) = Self::appdata_config_path() {
                    if appdata != target {
                        return self
                            .save_to(&appdata)
                            .map_err(|fb_err| format!("{first_err}; fallback gagal: {fb_err}"));
                    }
                }
                Err(first_err)
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut copy = self.clone();
        copy.sanitize();

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder config: {e}"))?;
        }
        let json = serde_json::to_string_pretty(&copy)
            .map_err(|e| format!("Gagal encode config JSON: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, json.as_bytes()) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Gagal menulis file temp config: {e}"));
        }
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Gagal menyimpan config: {e}"));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyHotkey {
    modifiers: u32,
    key_code: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacySlot {
    id: String,
    name: String,
    copy_hotkey: LegacyHotkey,
    paste_hotkey: LegacyHotkey,
    saved_text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyConfig {
    #[serde(default = "default_true")]
    auto_start: bool,
    #[serde(default)]
    persist_slot_contents: bool,
    #[serde(default)]
    paste_plain_text_only: bool,
    #[serde(default = "default_delay")]
    paste_restore_delay_ms: u32,
    #[serde(default)]
    slots: Vec<LegacySlot>,
}

fn default_true() -> bool {
    true
}

fn default_delay() -> u32 {
    120
}

fn try_migrate_legacy_config(path: &Path) -> Option<AppConfig> {
    let raw = std::fs::read_to_string(path).ok()?;
    let old: LegacyConfig = serde_json::from_str(&raw).ok()?;
    let mut cfg = AppConfig::default();
    cfg.auto_start = old.auto_start;
    cfg.persist_slot_contents = old.persist_slot_contents;
    cfg.paste_plain_text_only = old.paste_plain_text_only;
    cfg.paste_restore_delay_ms = old.paste_restore_delay_ms;
    if !old.slots.is_empty() {
        cfg.slots = old
            .slots
            .into_iter()
            .map(|s| SlotConfig {
                id: s.id,
                name: s.name,
                copy_hotkey: HotkeyBinding::new(s.copy_hotkey.modifiers, s.copy_hotkey.key_code),
                paste_hotkey: HotkeyBinding::new(s.paste_hotkey.modifiers, s.paste_hotkey.key_code),
                paste_mode: SlotPasteMode::FollowGlobal,
                text_transform: SlotTextTransform::None,
                saved_text: s.saved_text,
            })
            .collect();
    }
    Some(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_validation_blocks_standard_copy_paste_and_empty() {
        let ctrl_c = HotkeyBinding::new(MOD_CONTROL, VK_C);
        let ctrl_v = HotkeyBinding::new(MOD_CONTROL, VK_V);
        let ctrl_x = HotkeyBinding::new(MOD_CONTROL, VK_X);
        assert!(ctrl_c.is_reserved_normal_copy_paste());
        assert!(ctrl_v.is_reserved_normal_copy_paste());
        assert!(ctrl_x.is_reserved_normal_copy_paste());

        let ctrl_shift_c = HotkeyBinding::new(MOD_CONTROL | MOD_SHIFT, VK_C);
        assert!(ctrl_shift_c.is_valid());
        assert!(!ctrl_shift_c.is_reserved_normal_copy_paste());
        assert_eq!(ctrl_shift_c.format_display(), "Ctrl + Shift + C");

        let f9 = HotkeyBinding::new(0, 0x78);
        assert!(f9.is_valid());
        assert_eq!(f9.format_display(), "F9");

        let empty = HotkeyBinding::default();
        assert!(!empty.is_valid());
    }

    #[test]
    fn config_round_trip_preserves_slots_and_settings() {
        let tmp_dir = std::env::temp_dir().join("kosha_cfg_test");
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cfg_path = tmp_dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.persist_slot_contents = true;
        cfg.paste_plain_text_only = true;
        cfg.paste_restore_delay_ms = 210;
        cfg.slots[0].saved_text = Some("Kosha Test 1".to_string());
        cfg.save_to(&cfg_path).unwrap();

        let reloaded = AppConfig::load_from(&cfg_path);
        assert!(reloaded.auto_start);
        assert!(reloaded.persist_slot_contents);
        assert!(reloaded.paste_plain_text_only);
        assert_eq!(reloaded.paste_restore_delay_ms, 210);
        assert_eq!(reloaded.slots.len(), 2);
        assert_eq!(reloaded.slots[0].saved_text.as_deref(), Some("Kosha Test 1"));
        assert_eq!(reloaded.slots[0].copy_hotkey.format_display(), "Ctrl + Shift + C");

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn slot_paste_mode_resolution_and_exclusion_matching() {
        assert!(!SlotPasteMode::FollowGlobal.resolve(false));
        assert!(SlotPasteMode::FollowGlobal.resolve(true));
        assert!(SlotPasteMode::PlainTextOnly.resolve(false));
        assert!(!SlotPasteMode::FullFormat.resolve(true));

        let mut cfg = AppConfig::default();
        cfg.excluded_apps = AppConfig::parse_excluded_apps_csv(" KeePass.EXE, bitwarden , keepass, ");
        cfg.sanitize();
        assert_eq!(cfg.excluded_apps, vec!["keepass", "bitwarden"]);
        assert!(cfg.is_process_excluded("KeePass.exe"));
        assert!(cfg.is_process_excluded("bitwarden"));
        assert!(!cfg.is_process_excluded("notepad.exe"));
    }

    #[test]
    fn export_import_config_round_trip_and_invalid_json_error() {
        let tmp_dir = std::env::temp_dir().join(format!("kosha_exp_imp_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let export_path = tmp_dir.join("backup.json");
        let bad_path = tmp_dir.join("bad.json");

        let mut cfg = AppConfig::default();
        cfg.auto_clear_minutes = 45;
        cfg.tray_flash_feedback = false;
        cfg.audio_feedback = true;
        cfg.slots[0].paste_mode = SlotPasteMode::PlainTextOnly;
        cfg.save_to(&export_path).unwrap();

        let imported = AppConfig::import_from(&export_path).unwrap();
        assert_eq!(imported.auto_clear_minutes, 45);
        assert!(!imported.tray_flash_feedback);
        assert!(imported.audio_feedback);
        assert_eq!(imported.slots[0].paste_mode, SlotPasteMode::PlainTextOnly);

        std::fs::write(&bad_path, "{ not valid json }").unwrap();
        assert!(AppConfig::import_from(&bad_path).is_err());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn portable_and_privacy_fields_round_trip() {
        let tmp_dir = std::env::temp_dir().join(format!("kosha_priv_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cfg_path = tmp_dir.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.auto_clear_minutes = 9999; // clamped to 1440
        cfg.excluded_apps = vec!["1Password.exe".to_string(), "1password".to_string()];
        cfg.tray_flash_feedback = true;
        cfg.audio_feedback = true;
        cfg.slots[1].paste_mode = SlotPasteMode::FullFormat;
        cfg.save_to(&cfg_path).unwrap();

        let loaded = AppConfig::load_from(&cfg_path);
        assert_eq!(loaded.auto_clear_minutes, 1440);
        assert_eq!(loaded.excluded_apps, vec!["1password"]);
        assert!(loaded.tray_flash_feedback);
        assert!(loaded.audio_feedback);
        assert_eq!(loaded.slots[1].paste_mode, SlotPasteMode::FullFormat);
        assert!(AppConfig::portable_config_path()
            .file_name()
            .is_some_and(|n| n == crate::app_info::CONFIG_FILENAME));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn text_transform_variants_work_correctly() {
        assert_eq!(SlotTextTransform::None.apply("  a  "), "  a  ");
        assert_eq!(
            SlotTextTransform::TrimWhitespace.apply("  baris 1  \n   baris 2\t "),
            "baris 1\r\nbaris 2"
        );
        assert_eq!(
            SlotTextTransform::SingleLine.apply("  kata   pertama \r\n\n  kata kedua  "),
            "kata pertama kata kedua"
        );
        assert_eq!(SlotTextTransform::Uppercase.apply("Kosha"), "KOSHA");
        assert_eq!(SlotTextTransform::Lowercase.apply("KoShA"), "kosha");
    }

    #[test]
    fn compat_apps_matching_and_memory_limit_sanitization() {
        let mut cfg = AppConfig::default();
        assert!(cfg.compat_mode_enabled);
        assert!(cfg.is_shift_insert_compat_app("WindowsTerminal.exe"));
        assert!(cfg.is_shift_insert_compat_app("mstsc"));
        assert!(!cfg.is_shift_insert_compat_app("notepad.exe"));

        cfg.max_slot_memory_mb = 999;
        cfg.compat_extra_restore_delay_ms = 2500;
        cfg.compat_shift_insert_apps = AppConfig::parse_excluded_apps_csv(" cmd.exe , PWSH , cmd ");
        cfg.sanitize();
        assert_eq!(cfg.max_slot_memory_mb, 256);
        assert_eq!(cfg.compat_extra_restore_delay_ms, 1000);
        assert_eq!(cfg.compat_shift_insert_apps, vec!["cmd", "pwsh"]);
    }

    #[test]
    fn close_action_and_unique_config_filename_work() {
        assert_eq!(
            AppConfig::portable_config_path()
                .file_name()
                .and_then(|n| n.to_str()),
            Some("kosha-config.json")
        );

        let tmp_dir = std::env::temp_dir().join(format!("kosha_close_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let cfg_path = tmp_dir.join(app_info::CONFIG_FILENAME);

        let mut cfg = AppConfig::default();
        assert_eq!(cfg.close_action, CloseAction::Ask);
        cfg.close_action = CloseAction::MinimizeToTray;
        cfg.save_to(&cfg_path).unwrap();

        let reloaded = AppConfig::load_from(&cfg_path);
        assert_eq!(reloaded.close_action, CloseAction::MinimizeToTray);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
