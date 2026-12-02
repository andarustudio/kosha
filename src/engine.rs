use crate::autostart::{self, AutostartStatus};
use crate::clipboard::{self, ClipboardSnapshot, CopyStatus};
use crate::config::{
    AppConfig, HotkeyBinding, MOD_NOREPEAT, SlotConfig, SlotPasteMode, SlotTextTransform,
};
use crate::win_util::{self, RESTORE_TIMER_ID};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

const MAX_LOGS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotRuntimeSummary {
    pub id: String,
    pub name: String,
    pub copy_display: String,
    pub paste_display: String,
    pub paste_mode: SlotPasteMode,
    pub text_transform: SlotTextTransform,
    pub preview: String,
    pub has_content: bool,
    pub format_count: usize,
    pub size_bytes: usize,
    pub plain_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedState {
    pub config: AppConfig,
    pub paused: bool,
    pub hotkeys_suspended: bool,
    pub registration_errors: Vec<String>,
    pub slots: Vec<SlotRuntimeSummary>,
    pub last_action_note: String,
    pub autostart_status: AutostartStatus,
    pub is_elevated: bool,
    pub is_portable: bool,
    pub config_path: String,
    pub total_memory_bytes: usize,
    pub tray_config_version: u64,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Clone)]
pub enum EngineCommand {
    UpdateConfig(AppConfig),
    SetPaused(bool),
    SuspendHotkeys(bool),
    SetSlotPlainText { slot_id: String, text: String },
    ClearSlot(String),
    ClearAllSlots,
    ResetDefaults,
    RefreshAutostart,
    ClearLogs,
    SetPortableMode(bool),
}

#[derive(Clone)]
struct HotkeyTarget {
    slot_id: String,
    is_paste: bool,
    binding: HotkeyBinding,
}

pub struct ClipboardEngineManager {
    control_hwnd: isize,
    config: AppConfig,
    paused: bool,
    hotkeys_suspended: bool,
    slot_snapshots: HashMap<String, Arc<ClipboardSnapshot>>,
    hotkey_map: HashMap<i32, HotkeyTarget>,
    registration_errors: Vec<String>,
    pending_restore_backup: Option<ClipboardSnapshot>,
    pending_restore_seq: u32,
    last_completed_at: Option<Instant>,
    last_slot_activity_at: Option<Instant>,
    pending_tray_flash: bool,
    last_action_note: String,
    autostart_status: AutostartStatus,
    is_elevated: bool,
    tray_config_version: u64,
    logs: VecDeque<LogEntry>,
    pub shared: Arc<Mutex<SharedState>>,
}

impl ClipboardEngineManager {
    pub fn new(control_hwnd: isize, config: AppConfig) -> Self {
        let mut slot_snapshots: HashMap<String, Arc<ClipboardSnapshot>> = HashMap::new();
        for slot in &config.slots {
            if let Some(saved) = &slot.saved_text {
                if !saved.is_empty() {
                    slot_snapshots.insert(
                        slot.id.clone(),
                        Arc::new(ClipboardSnapshot::from_plain_text(saved)),
                    );
                }
            }
        }
        let initial_activity = if slot_snapshots.is_empty() {
            None
        } else {
            Some(Instant::now())
        };

        let is_elevated = win_util::is_elevated();
        let autostart_status = autostart::set_enabled(config.auto_start, config.start_minimized)
            .unwrap_or_else(|_| autostart::get_status());

        let initial_shared = SharedState {
            config: config.clone(),
            paused: false,
            hotkeys_suspended: false,
            registration_errors: Vec::new(),
            slots: Vec::new(),
            last_action_note: "Siap menerima shortcut.".to_string(),
            autostart_status: autostart_status.clone(),
            is_elevated,
            is_portable: AppConfig::is_portable_active(),
            config_path: AppConfig::config_path().display().to_string(),
            total_memory_bytes: 0,
            tray_config_version: 0,
            logs: VecDeque::new().into(),
        };

        let mut mgr = Self {
            control_hwnd,
            config,
            paused: false,
            hotkeys_suspended: false,
            slot_snapshots,
            hotkey_map: HashMap::new(),
            registration_errors: Vec::new(),
            pending_restore_backup: None,
            pending_restore_seq: 0,
            last_completed_at: None,
            last_slot_activity_at: initial_activity,
            pending_tray_flash: false,
            last_action_note: "Siap menerima shortcut.".to_string(),
            autostart_status,
            is_elevated,
            tray_config_version: 0,
            logs: VecDeque::with_capacity(MAX_LOGS),
            shared: Arc::new(Mutex::new(initial_shared)),
        };

        mgr.push_log("INFO", "Kosha - Multiple Clipboard dimulai.");
        mgr.register_all_hotkeys();
        mgr.publish_state();
        mgr
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn registration_error_count(&self) -> usize {
        self.registration_errors.len()
    }

    pub fn slot_count(&self) -> usize {
        self.config.slots.len()
    }

    pub fn take_pending_tray_flash(&mut self) -> bool {
        std::mem::take(&mut self.pending_tray_flash)
    }

    pub fn check_auto_clear_idle(&mut self) {
        if self.config.auto_clear_minutes == 0 || self.slot_snapshots.is_empty() {
            return;
        }
        let Some(last_at) = self.last_slot_activity_at else {
            return;
        };
        let threshold = Duration::from_secs(u64::from(self.config.auto_clear_minutes) * 60);
        if last_at.elapsed() >= threshold {
            let mins = self.config.auto_clear_minutes;
            self.slot_snapshots.clear();
            self.last_slot_activity_at = None;
            self.persist_config();
            self.tray_config_version = self.tray_config_version.wrapping_add(1);
            let msg = format!(
                "Auto-clear privasi: seluruh slot dikosongkan setelah {mins} menit idle."
            );
            self.last_action_note = msg.clone();
            self.push_log("INFO", &msg);
            self.publish_state();
        }
    }

    pub fn process_command(&mut self, cmd: EngineCommand) {
        match cmd {
            EngineCommand::UpdateConfig(mut new_cfg) => {
                new_cfg.sanitize();
                let autostart_changed = new_cfg.auto_start != self.config.auto_start
                    || new_cfg.start_minimized != self.config.start_minimized;

                self.config = new_cfg;
                // Keep snapshots only for slots that still exist
                let valid_ids: std::collections::HashSet<String> =
                    self.config.slots.iter().map(|s| s.id.clone()).collect();
                self.slot_snapshots.retain(|id, _| valid_ids.contains(id));
                if self.slot_snapshots.is_empty() {
                    self.last_slot_activity_at = None;
                }

                if autostart_changed {
                    match autostart::set_enabled(
                        self.config.auto_start,
                        self.config.start_minimized,
                    ) {
                        Ok(st) => self.autostart_status = st,
                        Err(e) => self.push_log("WARN", &e),
                    }
                }
                self.persist_config();
                self.register_all_hotkeys();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.push_log("INFO", "Konfigurasi diperbarui.");
                self.publish_state();
            }
            EngineCommand::SetPaused(paused) => {
                self.paused = paused;
                self.register_all_hotkeys();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.last_action_note = if paused {
                    "Shortcut dijeda sementara.".to_string()
                } else {
                    "Shortcut diaktifkan kembali.".to_string()
                };
                self.push_log("INFO", &self.last_action_note.clone());
                self.publish_state();
            }
            EngineCommand::SuspendHotkeys(suspended) => {
                self.hotkeys_suspended = suspended;
                self.register_all_hotkeys();
                self.publish_state();
            }
            EngineCommand::SetSlotPlainText { slot_id, text } => {
                if text.is_empty() {
                    self.slot_snapshots.remove(&slot_id);
                } else {
                    self.slot_snapshots.insert(
                        slot_id,
                        Arc::new(ClipboardSnapshot::from_plain_text(&text)),
                    );
                }
                self.last_slot_activity_at = if self.slot_snapshots.is_empty() {
                    None
                } else {
                    Some(Instant::now())
                };
                self.persist_config();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.publish_state();
            }
            EngineCommand::ClearSlot(slot_id) => {
                self.slot_snapshots.remove(&slot_id);
                if self.slot_snapshots.is_empty() {
                    self.last_slot_activity_at = None;
                }
                self.persist_config();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.last_action_note = "Isi slot dikosongkan.".to_string();
                self.publish_state();
            }
            EngineCommand::ClearAllSlots => {
                self.slot_snapshots.clear();
                self.last_slot_activity_at = None;
                self.persist_config();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.last_action_note = "Semua isi slot dikosongkan.".to_string();
                self.push_log("INFO", "Semua isi slot dikosongkan.");
                self.publish_state();
            }
            EngineCommand::ResetDefaults => {
                let dark = self.config.dark_mode;
                let mut def = AppConfig::default();
                def.dark_mode = dark;
                self.config = def;
                self.slot_snapshots.clear();
                self.last_slot_activity_at = None;
                if let Ok(st) =
                    autostart::set_enabled(self.config.auto_start, self.config.start_minimized)
                {
                    self.autostart_status = st;
                }
                self.persist_config();
                self.register_all_hotkeys();
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.last_action_note = "Pengaturan dikembalikan ke bawaan.".to_string();
                self.push_log("INFO", "Reset ke pengaturan bawaan.");
                self.publish_state();
            }
            EngineCommand::RefreshAutostart => {
                self.autostart_status = autostart::get_status();
                self.publish_state();
            }
            EngineCommand::ClearLogs => {
                self.logs.clear();
                self.publish_state();
            }
            EngineCommand::SetPortableMode(enable) => {
                match self.config.set_portable_mode(enable) {
                    Ok(path) => {
                        let mode_lbl = if enable { "Portable" } else { "AppData" };
                        let msg = format!(
                            "Mode konfigurasi diubah ke {} ({})",
                            mode_lbl,
                            path.display()
                        );
                        self.last_action_note = msg.clone();
                        self.push_log("INFO", &msg);
                    }
                    Err(e) => {
                        self.last_action_note = e.clone();
                        self.push_log("WARN", &e);
                    }
                }
                self.tray_config_version = self.tray_config_version.wrapping_add(1);
                self.publish_state();
            }
        }
    }

    pub fn handle_hotkey(&mut self, hotkey_id: i32) {
        if self.paused || self.hotkeys_suspended {
            return;
        }
        if let Some(last) = self.last_completed_at {
            if last.elapsed() < Duration::from_millis(40) {
                return;
            }
        }
        let Some(target) = self.hotkey_map.get(&hotkey_id).cloned() else {
            return;
        };
        let Some(slot) = self.find_slot(&target.slot_id).cloned() else {
            return;
        };

        let fg_proc = clipboard::get_foreground_process_name();

        if !target.is_paste && self.config.is_process_excluded(&fg_proc) {
            let msg = format!("Copy dilewati (aplikasi dikecualikan: {fg_proc})");
            self.last_action_note = msg.clone();
            self.push_log("INFO", &msg);
            self.last_completed_at = Some(Instant::now());
            self.publish_state();
            return;
        }

        // Temporarily unregister hotkeys so synthetic SendInput never triggers our own RegisterHotKey
        self.unregister_all_hotkeys();

        let carried_backup = self.consume_pending_backup_for_new_action();

        if !target.is_paste {
            let (ok, copied_snap, diag) = clipboard::perform_special_copy(
                self.control_hwnd,
                target.binding.key_code,
                &fg_proc,
                carried_backup,
            );
            let note = diag.summary_text();
            self.last_action_note = note.clone();

            if ok {
                let mut stored = false;
                if let Some(mut snap) = copied_snap {
                    if self.config.max_slot_memory_mb > 0 {
                        let max_bytes = (self.config.max_slot_memory_mb as usize) * 1024 * 1024;
                        if snap.total_bytes() > max_bytes {
                            let before_str = clipboard::format_byte_size(snap.total_bytes());
                            let _ = snap.trim_to_budget(max_bytes);
                            if !snap.has_content() || snap.total_bytes() > max_bytes {
                                let msg = format!(
                                    "[{}] Salinan dilewati: ukuran {before_str} melebihi batas memori {} MB.",
                                    slot.name, self.config.max_slot_memory_mb
                                );
                                self.last_action_note = msg.clone();
                                self.push_log("WARN", &msg);
                            } else {
                                let after_str = clipboard::format_byte_size(snap.total_bytes());
                                self.slot_snapshots.insert(slot.id.clone(), Arc::new(snap));
                                self.last_slot_activity_at = Some(Instant::now());
                                if self.config.persist_slot_contents {
                                    self.persist_config();
                                }
                                stored = true;
                                self.push_log(
                                    "INFO",
                                    &format!(
                                        "[{}] {} (diringkas {before_str} -> {after_str})",
                                        slot.name, note
                                    ),
                                );
                            }
                        } else {
                            self.slot_snapshots.insert(slot.id.clone(), Arc::new(snap));
                            self.last_slot_activity_at = Some(Instant::now());
                            if self.config.persist_slot_contents {
                                self.persist_config();
                            }
                            stored = true;
                            self.push_log("INFO", &format!("[{}] {}", slot.name, note));
                        }
                    } else {
                        self.slot_snapshots.insert(slot.id.clone(), Arc::new(snap));
                        self.last_slot_activity_at = Some(Instant::now());
                        if self.config.persist_slot_contents {
                            self.persist_config();
                        }
                        stored = true;
                        self.push_log("INFO", &format!("[{}] {}", slot.name, note));
                    }
                }
                if stored {
                    if self.config.tray_flash_feedback {
                        self.pending_tray_flash = true;
                    }
                    if self.config.audio_feedback {
                        win_util::play_subtle_feedback_sound(false);
                    }
                }
            } else if diag.status == CopyStatus::AccessDeniedElevated {
                self.push_log("WARN", &format!("[{}] {}", slot.name, note));
            } else {
                self.push_log("WARN", &format!("[{}] {}", slot.name, note));
            }
        } else {
            let slot_snap = self.slot_snapshots.get(&slot.id).cloned();
            let Some(snap) = slot_snap.filter(|s| s.has_content()) else {
                if let Some(b) = carried_backup {
                    b.restore(self.control_hwnd);
                }
                let msg = format!("Paste dilewati: {} masih kosong.", slot.name);
                self.last_action_note = msg.clone();
                self.push_log("WARN", &msg);
                self.register_all_hotkeys();
                self.last_completed_at = Some(Instant::now());
                self.publish_state();
                return;
            };

            let is_compat_app =
                self.config.compat_mode_enabled && self.config.is_shift_insert_compat_app(&fg_proc);
            let plain_only = slot.paste_mode.resolve(self.config.paste_plain_text_only);
            let transformed_snap;
            let effective_snap: &ClipboardSnapshot = if slot.text_transform != SlotTextTransform::None {
                if let Some(plain) = snap.get_plain_text().filter(|p| !p.is_empty()) {
                    let transformed = slot.text_transform.apply(&plain);
                    transformed_snap = ClipboardSnapshot::from_plain_text(&transformed);
                    &transformed_snap
                } else {
                    snap.as_ref()
                }
            } else {
                snap.as_ref()
            };

            let (ok, backup_to_restore, seq_after_set, diag) = clipboard::perform_special_paste_fast(
                self.control_hwnd,
                effective_snap,
                plain_only,
                is_compat_app,
                target.binding.key_code,
                &fg_proc,
                carried_backup,
            );
            let note = diag.summary_text();
            self.last_action_note = note.clone();

            if ok {
                self.last_slot_activity_at = Some(Instant::now());
                if let Some(backup) = backup_to_restore {
                    self.pending_restore_backup = Some(backup);
                    self.pending_restore_seq = seq_after_set;
                    let restore_delay = if is_compat_app {
                        self.config
                            .paste_restore_delay_ms
                            .saturating_add(self.config.compat_extra_restore_delay_ms)
                            .clamp(30, 1500)
                    } else {
                        self.config.paste_restore_delay_ms
                    };
                    self.schedule_restore_timer(restore_delay);
                }
                if self.config.tray_flash_feedback {
                    self.pending_tray_flash = true;
                }
                if self.config.audio_feedback {
                    win_util::play_subtle_feedback_sound(true);
                }
                self.push_log("INFO", &format!("[{}] {}", slot.name, note));
            } else {
                self.push_log("WARN", &format!("[{}] {}", slot.name, note));
            }
        }

        self.register_all_hotkeys();
        self.last_completed_at = Some(Instant::now());
        self.publish_state();
    }

    pub fn flush_pending_restore(&mut self) {
        self.kill_restore_timer();
        let Some(backup) = self.pending_restore_backup.take() else {
            self.pending_restore_seq = 0;
            return;
        };
        let expected_seq = self.pending_restore_seq;
        self.pending_restore_seq = 0;

        if clipboard::current_sequence_number() == expected_seq {
            backup.restore(self.control_hwnd);
        }
    }

    pub fn shutdown(&mut self) {
        self.flush_pending_restore();
        self.unregister_all_hotkeys();
        if self.config.persist_slot_contents {
            self.persist_config();
        }
    }

    fn consume_pending_backup_for_new_action(&mut self) -> Option<ClipboardSnapshot> {
        self.kill_restore_timer();
        let pending = self.pending_restore_backup.take();
        let expected_seq = self.pending_restore_seq;
        self.pending_restore_seq = 0;

        if let Some(snap) = pending {
            if clipboard::current_sequence_number() == expected_seq {
                return Some(snap);
            }
        }
        None
    }

    fn schedule_restore_timer(&self, delay_ms: u32) {
        if self.control_hwnd != 0 {
            let ms = delay_ms.clamp(30, 1500);
            unsafe {
                SetTimer(self.control_hwnd as HWND, RESTORE_TIMER_ID, ms, None);
            }
        }
    }

    fn kill_restore_timer(&self) {
        if self.control_hwnd != 0 {
            unsafe {
                let _ = KillTimer(self.control_hwnd as HWND, RESTORE_TIMER_ID);
            }
        }
    }

    fn register_all_hotkeys(&mut self) {
        self.unregister_all_hotkeys();
        self.registration_errors.clear();

        if self.paused || self.hotkeys_suspended || self.control_hwnd == 0 {
            return;
        }

        let mut next_id = 100i32;
        let slots = self.config.slots.clone();
        for slot in slots {
            self.register_single_binding(next_id, &slot, false, &slot.copy_hotkey);
            next_id += 1;
            self.register_single_binding(next_id, &slot, true, &slot.paste_hotkey);
            next_id += 1;
        }
    }

    fn register_single_binding(
        &mut self,
        id: i32,
        slot: &SlotConfig,
        is_paste: bool,
        binding: &HotkeyBinding,
    ) {
        if !binding.is_valid() {
            return;
        }
        let mods = HotkeyBinding::normalize_modifiers(binding.modifiers) | MOD_NOREPEAT;
        let ok = unsafe { RegisterHotKey(self.control_hwnd as HWND, id, mods, binding.key_code) } != 0;
        if ok {
            self.hotkey_map.insert(
                id,
                HotkeyTarget {
                    slot_id: slot.id.clone(),
                    is_paste,
                    binding: binding.clone(),
                },
            );
        } else {
            let kind = if is_paste { "Paste" } else { "Copy" };
            let err = format!("{} ({kind}: {})", slot.name, binding.format_display());
            self.push_log("WARN", &format!("Bentrok shortcut: {err}"));
            self.registration_errors.push(err);
        }
    }

    fn unregister_all_hotkeys(&mut self) {
        if self.control_hwnd != 0 {
            for &id in self.hotkey_map.keys() {
                unsafe {
                    let _ = UnregisterHotKey(self.control_hwnd as HWND, id);
                }
            }
        }
        self.hotkey_map.clear();
    }

    fn find_slot(&self, id: &str) -> Option<&SlotConfig> {
        self.config.slots.iter().find(|s| s.id == id)
    }

    fn persist_config(&mut self) {
        if self.config.persist_slot_contents {
            for slot in &mut self.config.slots {
                slot.saved_text = self
                    .slot_snapshots
                    .get(&slot.id)
                    .and_then(|s| s.get_plain_text())
                    .filter(|t| !t.is_empty());
            }
        } else {
            for slot in &mut self.config.slots {
                slot.saved_text = None;
            }
        }
        if let Err(e) = self.config.save() {
            self.push_log("WARN", &e);
        }
    }

    fn push_log(&mut self, level: &str, message: &str) {
        if self.logs.len() >= MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry {
            timestamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: message.to_string(),
        });
    }

    fn publish_state(&self) {
        let mut total_memory_bytes = 0usize;
        let slots: Vec<SlotRuntimeSummary> = self
            .config
            .slots
            .iter()
            .map(|s| {
                let snap = self.slot_snapshots.get(&s.id);
                let has_content = snap.is_some_and(|sn| sn.has_content());
                let preview = snap
                    .map(|sn| sn.get_display_summary())
                    .unwrap_or_else(|| "(Kosong)".to_string());
                let format_count = snap.map(|sn| sn.format_count()).unwrap_or(0);
                let size_bytes = snap.map(|sn| sn.total_bytes()).unwrap_or(0);
                total_memory_bytes = total_memory_bytes.saturating_add(size_bytes);
                let plain_text = snap
                    .and_then(|sn| sn.get_plain_text())
                    .unwrap_or_default();

                SlotRuntimeSummary {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    copy_display: s.copy_hotkey.format_display(),
                    paste_display: s.paste_hotkey.format_display(),
                    paste_mode: s.paste_mode,
                    text_transform: s.text_transform,
                    preview,
                    has_content,
                    format_count,
                    size_bytes,
                    plain_text,
                }
            })
            .collect();

        if let Ok(mut st) = self.shared.lock() {
            st.config = self.config.clone();
            st.paused = self.paused;
            st.hotkeys_suspended = self.hotkeys_suspended;
            st.registration_errors = self.registration_errors.clone();
            st.slots = slots;
            st.last_action_note = self.last_action_note.clone();
            st.autostart_status = self.autostart_status.clone();
            st.is_elevated = self.is_elevated;
            st.is_portable = AppConfig::is_portable_active();
            st.config_path = AppConfig::config_path().display().to_string();
            st.total_memory_bytes = total_memory_bytes;
            st.tray_config_version = self.tray_config_version;
            st.logs = self.logs.iter().cloned().collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_snapshot_lookup_is_zero_copy_and_budget_respects_limit() {
        let mut map: HashMap<String, Arc<ClipboardSnapshot>> = HashMap::new();
        let mut snap = ClipboardSnapshot::from_plain_text("Kosha Zero-Copy");
        snap.add_format(0xC777, vec![0x55; 8192]);
        assert!(snap.total_bytes() > 8192);
        assert!(snap.trim_to_budget(1024));
        assert_eq!(snap.get_plain_text().as_deref(), Some("Kosha Zero-Copy"));

        let arc_stored = Arc::new(snap);
        map.insert("slot-1".to_string(), Arc::clone(&arc_stored));
        let fetched = map.get("slot-1").cloned().expect("slot exists");
        assert!(Arc::ptr_eq(&arc_stored, &fetched));
    }
}
