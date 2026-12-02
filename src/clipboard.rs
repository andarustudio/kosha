use crate::config::AppConfig;
use crate::win_util;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GlobalFree, HANDLE, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_C, VK_INSERT, VK_LBUTTON,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

pub const CF_TEXT: u32 = 1;
pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_ENHMETAFILE: u32 = 14;
pub const CF_HDROP: u32 = 15;
pub const CF_DIBV5: u32 = 17;
pub const CF_OWNERDISPLAY: u32 = 0x0080;
pub const CF_DSPTEXT: u32 = 0x0081;
pub const CF_DSPBITMAP: u32 = 0x0082;
pub const CF_DSPMETAFILEPICT: u32 = 0x0083;
pub const CF_DSPENHMETAFILE: u32 = 0x008E;

const MAX_FORMAT_BYTES: usize = 64 * 1024 * 1024;
const ERROR_ACCESS_DENIED: u32 = 5;
const OPEN_RETRY_DELAYS_MS: [u64; 5] = [2, 4, 8, 12, 20];

fn fmt_include_history() -> u32 {
    static VAL: OnceLock<u32> = OnceLock::new();
    *VAL.get_or_init(|| register_fmt("CanIncludeInClipboardHistory"))
}

fn fmt_exclude_monitor() -> u32 {
    static VAL: OnceLock<u32> = OnceLock::new();
    *VAL.get_or_init(|| register_fmt("ExcludeClipboardContentFromMonitorProcessing"))
}

fn fmt_png() -> u32 {
    static VAL: OnceLock<u32> = OnceLock::new();
    *VAL.get_or_init(|| register_fmt("PNG"))
}

fn cached_skip_formats() -> &'static [u32; 5] {
    static SKIP_FMTS: OnceLock<[u32; 5]> = OnceLock::new();
    SKIP_FMTS.get_or_init(|| {
        [
            register_fmt("DataObject"),
            register_fmt("Ole Private Data"),
            fmt_include_history(),
            fmt_exclude_monitor(),
            register_fmt("CanUploadToCloudClipboard"),
        ]
    })
}

fn register_fmt(name: &str) -> u32 {
    let w = win_util::to_wide(name);
    unsafe { RegisterClipboardFormatW(w.as_ptr()) }
}

fn open_clipboard_with_backoff(owner: HWND) -> bool {
    if unsafe { OpenClipboard(owner) } != 0 {
        return true;
    }
    for delay_ms in OPEN_RETRY_DELAYS_MS {
        thread::sleep(Duration::from_millis(delay_ms));
        if unsafe { OpenClipboard(owner) } != 0 {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyStatus {
    Success,
    NoDataCopied,
    AccessDeniedElevated,
    ClipboardBusy,
}

#[derive(Debug, Clone)]
pub struct OperationDiagnostic {
    pub operation: &'static str,
    pub status: CopyStatus,
    pub target_process: String,
    pub elapsed_ms: u64,
    pub send_input_returned: u32,
    pub last_win32_error: u32,
    pub seq_before: u32,
    pub seq_after: u32,
    pub fallback_used: bool,
    pub format_count: usize,
    pub paste_method: &'static str,
}

impl OperationDiagnostic {
    fn new(operation: &'static str, target_process: &str) -> Self {
        Self {
            operation,
            status: CopyStatus::NoDataCopied,
            target_process: target_process.to_string(),
            elapsed_ms: 0,
            send_input_returned: 0,
            last_win32_error: 0,
            seq_before: 0,
            seq_after: 0,
            fallback_used: false,
            format_count: 0,
            paste_method: "",
        }
    }

    pub fn summary_text(&self) -> String {
        match self.status {
            CopyStatus::Success => {
                let extra = if self.fallback_used {
                    ", Ctrl+Ins"
                } else if self.paste_method == "Shift+Ins" {
                    ", Shift+Ins"
                } else {
                    ""
                };
                format!(
                    "{} OK ({}, {} ms, {} fmt{extra})",
                    self.operation, self.target_process, self.elapsed_ms, self.format_count
                )
            }
            CopyStatus::AccessDeniedElevated => format!(
                "{} ditolak UIPI/Admin pada {} (err={})",
                self.operation, self.target_process, self.last_win32_error
            ),
            CopyStatus::ClipboardBusy => {
                format!("{}: clipboard sibuk ({})", self.operation, self.target_process)
            }
            CopyStatus::NoDataCopied => format!(
                "{}: tidak ada data tersalin ({}, {} ms, si={}, err={})",
                self.operation,
                self.target_process,
                self.elapsed_ms,
                self.send_input_returned,
                self.last_win32_error
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipboardFormatEntry {
    pub format_id: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct ClipboardSnapshot {
    pub entries: Vec<ClipboardFormatEntry>,
    pub capture_succeeded: bool,
    pub was_empty: bool,
}

impl ClipboardSnapshot {
    pub fn has_content(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn format_count(&self) -> usize {
        self.entries.len()
    }

    pub fn total_bytes(&self) -> usize {
        self.entries.iter().map(|e| e.data.len()).sum()
    }

    pub fn trim_to_budget(&mut self, max_bytes: usize) -> bool {
        if max_bytes == 0 || self.total_bytes() <= max_bytes {
            return false;
        }
        if let Some(plain) = self.get_plain_text() {
            if !plain.is_empty() {
                let plain_snap = Self::from_plain_text(&plain);
                if plain_snap.total_bytes() <= max_bytes {
                    self.entries = plain_snap.entries;
                    return true;
                }
            }
        }
        while self.total_bytes() > max_bytes && !self.entries.is_empty() {
            if let Some((max_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .max_by_key(|(_, e)| e.data.len())
            {
                self.entries.remove(max_idx);
            } else {
                break;
            }
        }
        if self.entries.is_empty() {
            self.was_empty = true;
        }
        true
    }

    pub fn contains_format(&self, fmt: u32) -> bool {
        self.entries.iter().any(|e| e.format_id == fmt)
    }

    pub fn get_format_bytes(&self, fmt: u32) -> Option<&[u8]> {
        self.entries
            .iter()
            .find(|e| e.format_id == fmt)
            .map(|e| e.data.as_slice())
    }

    #[cfg(test)]
    pub fn add_format(&mut self, format_id: u32, data: Vec<u8>) {
        if data.is_empty() {
            return;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.format_id == format_id) {
            existing.data = data;
        } else {
            self.entries.push(ClipboardFormatEntry { format_id, data });
        }
        self.capture_succeeded = true;
        self.was_empty = false;
    }

    pub fn from_plain_text(text: &str) -> Self {
        if text.is_empty() {
            return Self {
                entries: Vec::new(),
                capture_succeeded: true,
                was_empty: true,
            };
        }
        let utf16: Vec<u8> = text
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(|u| u.to_le_bytes())
            .collect();
        Self {
            entries: vec![ClipboardFormatEntry {
                format_id: CF_UNICODETEXT,
                data: utf16,
            }],
            capture_succeeded: true,
            was_empty: false,
        }
    }

    pub fn capture() -> Self {
        Self::capture_inner(false)
    }

    pub fn capture_and_clear() -> Self {
        Self::capture_inner(true)
    }

    fn capture_inner(clear_after: bool) -> Self {
        let mut snap = Self::default();
        if open_clipboard_with_backoff(null_mut()) {
            unsafe {
                let count = CountClipboardFormats();
                if count == 0 {
                    CloseClipboard();
                    snap.capture_succeeded = true;
                    snap.was_empty = true;
                    return snap;
                }

                let mut fmt = EnumClipboardFormats(0);
                while fmt != 0 {
                    if !should_skip_format(fmt) {
                        if let Some(bytes) = read_open_clipboard_format_bytes(fmt) {
                            if !bytes.is_empty() {
                                snap.entries.push(ClipboardFormatEntry {
                                    format_id: fmt,
                                    data: bytes,
                                });
                            }
                        }
                    }
                    fmt = EnumClipboardFormats(fmt);
                }

                // If app only placed CF_BITMAP, ask Windows to synthesize CF_DIB bytes
                if !snap.contains_format(CF_DIB)
                    && !snap.contains_format(CF_DIBV5)
                    && IsClipboardFormatAvailable(CF_DIB) != 0
                {
                    if let Some(dib) = read_open_clipboard_format_bytes(CF_DIB) {
                        if !dib.is_empty() {
                            snap.entries.push(ClipboardFormatEntry {
                                format_id: CF_DIB,
                                data: dib,
                            });
                        }
                    }
                }

                if clear_after {
                    EmptyClipboard();
                }
                CloseClipboard();
            }
            snap.capture_succeeded = true;
            snap.was_empty = false;
            return snap;
        }

        snap.capture_succeeded = false;
        snap
    }

    pub fn write_to_clipboard(&self, owner_hwnd: isize, plain_text_only: bool) -> bool {
        if self.entries.is_empty() {
            return false;
        }

        if plain_text_only {
            if let Some(plain) = self.get_plain_text() {
                if !plain.is_empty() {
                    let plain_snap = Self::from_plain_text(&plain);
                    return write_entries_win32(owner_hwnd, &plain_snap.entries);
                }
            }
        }

        write_entries_win32(owner_hwnd, &self.entries)
    }

    pub fn restore(&self, owner_hwnd: isize) {
        if !self.capture_succeeded {
            return;
        }
        if self.was_empty {
            if unsafe { CountClipboardFormats() } > 0 {
                let _ = clear_clipboard_win32();
            }
            return;
        }
        if !self.entries.is_empty() {
            let _ = self.write_to_clipboard(owner_hwnd, false);
        }
    }

    pub fn get_plain_text(&self) -> Option<String> {
        if let Some(uni) = self.get_format_bytes(CF_UNICODETEXT) {
            if uni.len() >= 2 {
                let mut u16s = Vec::with_capacity(uni.len() / 2);
                for chunk in uni.chunks_exact(2) {
                    let ch = u16::from_le_bytes([chunk[0], chunk[1]]);
                    if ch == 0 {
                        break;
                    }
                    u16s.push(ch);
                }
                return Some(String::from_utf16_lossy(&u16s));
            }
        }

        if let Some(ansi) = self.get_format_bytes(CF_TEXT) {
            if !ansi.is_empty() {
                let end = ansi.iter().position(|&b| b == 0).unwrap_or(ansi.len());
                return Some(String::from_utf8_lossy(&ansi[..end]).into_owned());
            }
        }

        None
    }

    pub fn get_display_summary(&self) -> String {
        if self.entries.is_empty() {
            return "(Kosong)".to_string();
        }

        if let Some(text) = self.get_plain_text() {
            if !text.is_empty() {
                let cleaned = text.replace(['\r', '\n'], " ");
                let trimmed = cleaned.trim();
                let mut preview = String::new();
                let mut count = 0usize;
                for ch in trimmed.chars() {
                    if count >= 34 {
                        preview.push_str("...");
                        break;
                    }
                    preview.push(ch);
                    count += 1;
                }
                let char_len = text.chars().count();
                if self.entries.len() > 1 && !self.contains_format(CF_HDROP) {
                    return format!("{preview} ({char_len} kar., {} fmt)", self.entries.len());
                }
                return format!("{preview} ({char_len} kar.)");
            }
        }

        if let Some(hdrop) = self.get_format_bytes(CF_HDROP) {
            if hdrop.len() >= 20 {
                return parse_drop_files_summary(hdrop);
            }
        }

        if let Some(dib) = self
            .get_format_bytes(CF_DIB)
            .or_else(|| self.get_format_bytes(CF_DIBV5))
        {
            if dib.len() >= 16 {
                let bi_size = i32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
                if bi_size >= 40 {
                    let w = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
                    let h = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]).abs();
                    if w > 0 && h > 0 {
                        return format!("[Gambar {w}x{h}]");
                    }
                }
            }
            return "[Gambar]".to_string();
        }

        let png_fmt = fmt_png();
        if png_fmt != 0 && self.contains_format(png_fmt) {
            return "[Gambar PNG]".to_string();
        }

        format!("[Data: {} format]", self.entries.len())
    }
}

fn parse_drop_files_summary(data: &[u8]) -> String {
    let offset = i32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let is_wide = i32::from_le_bytes([data[16], data[17], data[18], data[19]]) != 0;
    if offset < 20 || offset >= data.len() {
        return "[File]".to_string();
    }

    let mut paths: Vec<String> = Vec::new();
    let payload = &data[offset..];
    if is_wide {
        let mut cur: Vec<u16> = Vec::new();
        for chunk in payload.chunks_exact(2) {
            let ch = u16::from_le_bytes([chunk[0], chunk[1]]);
            if ch == 0 {
                if cur.is_empty() {
                    break;
                }
                paths.push(String::from_utf16_lossy(&cur));
                cur.clear();
            } else {
                cur.push(ch);
            }
        }
    } else {
        let mut cur: Vec<u8> = Vec::new();
        for &b in payload {
            if b == 0 {
                if cur.is_empty() {
                    break;
                }
                paths.push(String::from_utf8_lossy(&cur).into_owned());
                cur.clear();
            } else {
                cur.push(b);
            }
        }
    }

    if paths.is_empty() {
        return "[File]".to_string();
    }

    let first_name = Path::new(&paths[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&paths[0]);
    if paths.len() == 1 {
        format!("[1 File: {first_name}]")
    } else {
        format!("[{} File: {first_name}, ...]", paths.len())
    }
}

unsafe fn read_open_clipboard_format_bytes(fmt: u32) -> Option<Vec<u8>> {
    let h_mem = GetClipboardData(fmt);
    if h_mem.is_null() {
        return None;
    }
    let raw_size = GlobalSize(h_mem);
    if raw_size == 0 || raw_size > MAX_FORMAT_BYTES {
        return None;
    }
    let ptr = GlobalLock(h_mem);
    if ptr.is_null() {
        return None;
    }
    let slice = std::slice::from_raw_parts(ptr as *const u8, raw_size);
    let vec = slice.to_vec();
    GlobalUnlock(h_mem);
    Some(vec)
}

fn should_skip_format(fmt: u32) -> bool {
    if matches!(
        fmt,
        CF_BITMAP
            | CF_METAFILEPICT
            | CF_PALETTE
            | CF_ENHMETAFILE
            | CF_OWNERDISPLAY
            | CF_DSPTEXT
            | CF_DSPBITMAP
            | CF_DSPMETAFILEPICT
            | CF_DSPENHMETAFILE
    ) {
        return true;
    }

    if fmt >= 0xC000 {
        return cached_skip_formats()
            .iter()
            .any(|&skip_id| skip_id != 0 && skip_id == fmt);
    }

    false
}

pub fn can_open_clipboard_for_test(owner_hwnd: isize) -> Result<(), u32> {
    unsafe {
        if OpenClipboard(owner_hwnd as HWND) != 0 {
            CloseClipboard();
            Ok(())
        } else {
            Err(GetLastError())
        }
    }
}

pub fn clear_clipboard_win32() -> bool {
    if open_clipboard_with_backoff(null_mut()) {
        unsafe {
            EmptyClipboard();
            CloseClipboard();
        }
        return true;
    }
    false
}

pub fn write_entries_win32(owner_hwnd: isize, entries: &[ClipboardFormatEntry]) -> bool {
    if entries.is_empty() {
        return false;
    }

    let owner = owner_hwnd as HWND;
    let zero_dword = [0u8; 4];

    if open_clipboard_with_backoff(owner) {
        let mut any_written = false;
        unsafe {
            EmptyClipboard();
            for entry in entries {
                if !entry.data.is_empty() && set_format_bytes(entry.format_id, &entry.data) {
                    any_written = true;
                }
            }
            if any_written {
                let f_hist = fmt_include_history();
                if f_hist != 0 {
                    let _ = set_format_bytes(f_hist, &zero_dword);
                }
                let f_excl = fmt_exclude_monitor();
                if f_excl != 0 {
                    let _ = set_format_bytes(f_excl, &zero_dword);
                }
            }
            CloseClipboard();
        }
        return any_written;
    }

    false
}

unsafe fn set_format_bytes(format: u32, bytes: &[u8]) -> bool {
    let h_mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if h_mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(h_mem);
    if ptr.is_null() {
        GlobalFree(h_mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
    GlobalUnlock(h_mem);

    if SetClipboardData(format, h_mem as HANDLE).is_null() {
        GlobalFree(h_mem);
        return false;
    }
    true
}

pub fn current_sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn perform_special_copy(
    owner_hwnd: isize,
    trigger_vk: u32,
    target_process: &str,
    existing_backup: Option<ClipboardSnapshot>,
) -> (bool, Option<ClipboardSnapshot>, OperationDiagnostic) {
    let mut diag = OperationDiagnostic::new("Copy", target_process);
    let started = Instant::now();

    let backup = match existing_backup {
        Some(b) => {
            if unsafe { CountClipboardFormats() } > 0 {
                let _ = clear_clipboard_win32();
            }
            b
        }
        None => ClipboardSnapshot::capture_and_clear(),
    };
    let mut copied_snapshot: Option<ClipboardSnapshot> = None;

    let seq_before = current_sequence_number();
    diag.seq_before = seq_before;

    wait_for_mouse_and_trigger_fast(trigger_vk);

    let (send_ret, win32_err) = send_ctrl_combo(VK_C as u16, trigger_vk);
    diag.send_input_returned = send_ret;
    diag.last_win32_error = win32_err;

    if send_ret == 0 && win32_err == ERROR_ACCESS_DENIED {
        diag.status = CopyStatus::AccessDeniedElevated;
    } else if let Some(captured) = poll_clipboard_for_snapshot_fast(seq_before, 300) {
        diag.format_count = captured.format_count();
        diag.status = CopyStatus::Success;
        copied_snapshot = Some(captured);
    } else if send_ret > 0 {
        diag.fallback_used = true;
        let (fb_ret, fb_err) = send_ctrl_combo(VK_INSERT, trigger_vk);
        if fb_ret == 0 && fb_err == ERROR_ACCESS_DENIED {
            diag.last_win32_error = fb_err;
            diag.status = CopyStatus::AccessDeniedElevated;
        } else if let Some(captured) = poll_clipboard_for_snapshot_fast(seq_before, 200) {
            diag.format_count = captured.format_count();
            diag.status = CopyStatus::Success;
            copied_snapshot = Some(captured);
        } else {
            diag.status = CopyStatus::NoDataCopied;
        }
    } else {
        diag.status = CopyStatus::NoDataCopied;
    }

    diag.seq_after = current_sequence_number();
    backup.restore(owner_hwnd);
    diag.elapsed_ms = started.elapsed().as_millis() as u64;
    save_diagnostic_log(&diag);

    (copied_snapshot.is_some(), copied_snapshot, diag)
}

pub fn format_byte_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn perform_special_paste_fast(
    owner_hwnd: isize,
    slot_snapshot: &ClipboardSnapshot,
    plain_text_only: bool,
    use_shift_insert: bool,
    trigger_vk: u32,
    target_process: &str,
    existing_backup: Option<ClipboardSnapshot>,
) -> (bool, Option<ClipboardSnapshot>, u32, OperationDiagnostic) {
    let mut diag = OperationDiagnostic::new("Paste", target_process);
    let started = Instant::now();

    if !slot_snapshot.has_content() {
        if let Some(b) = existing_backup {
            b.restore(owner_hwnd);
        }
        diag.status = CopyStatus::NoDataCopied;
        diag.elapsed_ms = started.elapsed().as_millis() as u64;
        return (false, None, 0, diag);
    }

    let backup = existing_backup.unwrap_or_else(ClipboardSnapshot::capture);
    if !slot_snapshot.write_to_clipboard(owner_hwnd, plain_text_only) {
        backup.restore(owner_hwnd);
        diag.status = CopyStatus::ClipboardBusy;
        diag.elapsed_ms = started.elapsed().as_millis() as u64;
        save_diagnostic_log(&diag);
        return (false, None, 0, diag);
    }

    let seq_after_set = current_sequence_number();
    diag.seq_before = seq_after_set;
    diag.format_count = slot_snapshot.format_count();

    wait_for_mouse_and_trigger_fast(trigger_vk);

    let (send_ret, win32_err) = if use_shift_insert {
        diag.paste_method = "Shift+Ins";
        send_shift_insert_combo(trigger_vk)
    } else {
        diag.paste_method = "Ctrl+V";
        send_ctrl_combo(VK_V, trigger_vk)
    };
    diag.send_input_returned = send_ret;
    diag.last_win32_error = win32_err;
    diag.seq_after = current_sequence_number();

    if send_ret == 0 && win32_err == ERROR_ACCESS_DENIED {
        if diag.seq_after == seq_after_set {
            backup.restore(owner_hwnd);
        }
        diag.status = CopyStatus::AccessDeniedElevated;
        diag.elapsed_ms = started.elapsed().as_millis() as u64;
        save_diagnostic_log(&diag);
        return (false, None, 0, diag);
    }

    diag.status = CopyStatus::Success;
    diag.elapsed_ms = started.elapsed().as_millis() as u64;
    save_diagnostic_log(&diag);
    (true, Some(backup), seq_after_set, diag)
}

fn poll_clipboard_for_snapshot_fast(seq_before: u32, timeout_ms: u64) -> Option<ClipboardSnapshot> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(timeout_ms) {
        let sleep_ms = if started.elapsed() < Duration::from_millis(40) {
            2
        } else {
            5
        };
        thread::sleep(Duration::from_millis(sleep_ms));
        if current_sequence_number() != seq_before && unsafe { CountClipboardFormats() } > 0 {
            let snap = ClipboardSnapshot::capture();
            if snap.capture_succeeded && snap.has_content() {
                return Some(snap);
            }
        }
    }
    None
}

fn is_key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) & (0x8000u16 as i16)) != 0 }
}

fn wait_for_mouse_and_trigger_fast(trigger_vk: u32) {
    let sw_mouse = Instant::now();
    while is_key_down(VK_LBUTTON) && sw_mouse.elapsed() < Duration::from_millis(120) {
        thread::sleep(Duration::from_millis(5));
    }

    if trigger_vk > 0 && trigger_vk <= 0xFFFF {
        let sw_trig = Instant::now();
        while is_key_down(trigger_vk as u16) && sw_trig.elapsed() < Duration::from_millis(45) {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

pub fn send_ctrl_combo(target_vk: u16, trigger_vk: u32) -> (u32, u32) {
    let interfering = [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
    let mut reset_inputs: Vec<INPUT> = Vec::new();

    let alt_or_win_down =
        is_key_down(VK_LMENU) || is_key_down(VK_RMENU) || is_key_down(VK_LWIN) || is_key_down(VK_RWIN);
    let lctrl_down = is_key_down(VK_LCONTROL);
    let rctrl_down = is_key_down(VK_RCONTROL);
    let mut masked_with_temp_lctrl = false;

    if alt_or_win_down && !lctrl_down {
        reset_inputs.push(make_key_input(VK_LCONTROL, false));
        masked_with_temp_lctrl = true;
    }

    for &vk in &interfering {
        if is_key_down(vk) {
            reset_inputs.push(make_key_input(vk, true));
        }
    }

    if trigger_vk > 0 && trigger_vk <= 0xFF && is_key_down(trigger_vk as u16) {
        reset_inputs.push(make_key_input(trigger_vk as u16, true));
    }

    if rctrl_down {
        reset_inputs.push(make_key_input(VK_RCONTROL, true));
    }

    if masked_with_temp_lctrl {
        reset_inputs.push(make_key_input(VK_LCONTROL, true));
    }

    if !reset_inputs.is_empty() {
        let (reset_ret, reset_err) = send_input_slice(&reset_inputs);
        if reset_ret == 0 && reset_err == ERROR_ACCESS_DENIED {
            return (0, reset_err);
        }
        thread::sleep(Duration::from_millis(12));
    }

    // Keep physical LCtrl intact if held so continuous Ctrl+C works immediately afterwards
    if is_key_down(VK_LCONTROL) {
        let press = [make_key_input(target_vk, false)];
        let (ret, err) = send_input_slice(&press);
        if ret == 0 {
            return (0, err);
        }
        thread::sleep(Duration::from_millis(10));
        let release = [make_key_input(target_vk, true)];
        let _ = send_input_slice(&release);
        (ret, err)
    } else {
        let press = [
            make_key_input(VK_LCONTROL, false),
            make_key_input(target_vk, false),
        ];
        let (ret, err) = send_input_slice(&press);
        if ret == 0 {
            return (0, err);
        }
        thread::sleep(Duration::from_millis(10));
        let release = [
            make_key_input(target_vk, true),
            make_key_input(VK_LCONTROL, true),
        ];
        let _ = send_input_slice(&release);
        (ret, err)
    }
}

pub fn send_shift_insert_combo(trigger_vk: u32) -> (u32, u32) {
    let interfering = [
        VK_LCONTROL,
        VK_RCONTROL,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
        VK_RSHIFT,
    ];
    let mut reset_inputs: Vec<INPUT> = Vec::new();

    let alt_or_win_down =
        is_key_down(VK_LMENU) || is_key_down(VK_RMENU) || is_key_down(VK_LWIN) || is_key_down(VK_RWIN);
    let lctrl_down = is_key_down(VK_LCONTROL);
    let mut masked_with_temp_lctrl = false;

    if alt_or_win_down && !lctrl_down {
        reset_inputs.push(make_key_input(VK_LCONTROL, false));
        masked_with_temp_lctrl = true;
    }

    for &vk in &interfering {
        if is_key_down(vk) {
            reset_inputs.push(make_key_input(vk, true));
        }
    }

    if trigger_vk > 0 && trigger_vk <= 0xFF && is_key_down(trigger_vk as u16) {
        reset_inputs.push(make_key_input(trigger_vk as u16, true));
    }

    if masked_with_temp_lctrl {
        reset_inputs.push(make_key_input(VK_LCONTROL, true));
    }

    if !reset_inputs.is_empty() {
        let (reset_ret, reset_err) = send_input_slice(&reset_inputs);
        if reset_ret == 0 && reset_err == ERROR_ACCESS_DENIED {
            return (0, reset_err);
        }
        thread::sleep(Duration::from_millis(12));
    }

    let lshift_already_down = is_key_down(VK_LSHIFT);
    if lshift_already_down {
        let press = [make_key_input(VK_INSERT, false)];
        let (ret, err) = send_input_slice(&press);
        if ret == 0 {
            return (0, err);
        }
        thread::sleep(Duration::from_millis(12));
        let release = [make_key_input(VK_INSERT, true)];
        let _ = send_input_slice(&release);
        (ret, err)
    } else {
        let press = [
            make_key_input(VK_LSHIFT, false),
            make_key_input(VK_INSERT, false),
        ];
        let (ret, err) = send_input_slice(&press);
        if ret == 0 {
            return (0, err);
        }
        thread::sleep(Duration::from_millis(12));
        let release = [
            make_key_input(VK_INSERT, true),
            make_key_input(VK_LSHIFT, true),
        ];
        let _ = send_input_slice(&release);
        (ret, err)
    }
}

fn send_input_slice(inputs: &[INPUT]) -> (u32, u32) {
    if inputs.is_empty() {
        return (0, 0);
    }
    let ret = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    let err = if ret == 0 {
        unsafe { GetLastError() }
    } else {
        0
    };
    (ret, err)
}

fn make_key_input(vk: u16, key_up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
    let mut flags = if key_up { KEYEVENTF_KEYUP } else { 0 };
    if matches!(
        vk,
        VK_RCONTROL | VK_RMENU | VK_LWIN | VK_RWIN | VK_INSERT
    ) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn get_foreground_process_name() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return "none".to_string();
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return "unknown".to_string();
        }
        let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc_h.is_null() {
            return format!("pid:{pid}");
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc_h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(proc_h);
        if ok == 0 || len == 0 {
            return format!("pid:{pid}");
        }
        let path_str = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&path_str)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    }
}

fn diag_log_sender() -> &'static mpsc::Sender<String> {
    static TX: OnceLock<mpsc::Sender<String>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<String>();
        let _ = thread::Builder::new()
            .name("kosha-diag-log".to_string())
            .spawn(move || {
                while let Ok(mut latest) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        latest = newer;
                    }
                    let dir = AppConfig::config_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let path = dir.join("last-diag.txt");
                    let _ = std::fs::write(path, latest.as_bytes());
                }
            });
        tx
    })
}

fn save_diagnostic_log(diag: &OperationDiagnostic) {
    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!(
        "{ts} | {} | seq={}->{} | si={} | err={} | fb={}\n",
        diag.summary_text(),
        diag.seq_before,
        diag.seq_after,
        diag.send_input_returned,
        diag.last_win32_error,
        diag.fallback_used
    );
    let _ = diag_log_sender().send(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win32_input_struct_size_and_scancodes_are_valid() {
        let expected = if std::mem::size_of::<usize>() == 8 {
            40
        } else {
            28
        };
        assert_eq!(std::mem::size_of::<INPUT>(), expected);

        let sc_c = unsafe { MapVirtualKeyW(VK_C as u32, MAPVK_VK_TO_VSC) };
        let sc_v = unsafe { MapVirtualKeyW(VK_V as u32, MAPVK_VK_TO_VSC) };
        let sc_ins = unsafe { MapVirtualKeyW(VK_INSERT as u32, MAPVK_VK_TO_VSC) };
        assert_ne!(sc_c, 0);
        assert_ne!(sc_v, 0);
        assert_ne!(sc_ins, 0);
    }

    #[test]
    fn snapshot_plain_text_and_summary_work() {
        let mut snap = ClipboardSnapshot::from_plain_text("Halo Kosha\r\nBaris 2");
        assert!(snap.has_content());
        assert_eq!(
            snap.get_plain_text().as_deref(),
            Some("Halo Kosha\r\nBaris 2")
        );
        assert!(snap.get_display_summary().contains("Halo Kosha"));

        snap.add_format(0xC123, vec![1, 2, 3, 4]);
        assert_eq!(snap.format_count(), 2);
        assert!(snap.get_display_summary().contains("2 fmt"));
    }

    #[test]
    fn snapshot_byte_size_and_budget_trimming_work() {
        let mut snap = ClipboardSnapshot::from_plain_text("Halo");
        let text_bytes = snap.total_bytes();
        assert_eq!(text_bytes, 10); // "Halo\0" UTF-16 LE = 5 * 2 bytes
        assert_eq!(format_byte_size(512), "512 B");
        assert_eq!(format_byte_size(2048), "2.0 KB");
        assert_eq!(format_byte_size(2 * 1024 * 1024), "2.00 MB");

        // Add large custom binary format exceeding budget
        snap.add_format(0xC999, vec![0xAA; 5000]);
        assert!(snap.total_bytes() > 5000);
        assert!(snap.trim_to_budget(1024));
        // Kept compact plain text within budget
        assert_eq!(snap.total_bytes(), text_bytes);
        assert_eq!(snap.get_plain_text().as_deref(), Some("Halo"));

        // Budget smaller than even plain text drops oversized data cleanly
        let mut big = ClipboardSnapshot::from_plain_text("Too large");
        assert!(big.trim_to_budget(4));
        assert!(!big.has_content());
    }

    #[test]
    fn should_skip_format_uses_cached_ids_correctly() {
        assert!(should_skip_format(CF_BITMAP));
        assert!(should_skip_format(CF_OWNERDISPLAY));
        assert!(!should_skip_format(CF_UNICODETEXT));
        assert!(!should_skip_format(CF_HDROP));

        let data_obj = register_fmt("DataObject");
        if data_obj != 0 {
            assert!(should_skip_format(data_obj));
        }
        let hist = register_fmt("CanIncludeInClipboardHistory");
        if hist != 0 {
            assert!(should_skip_format(hist));
        }
        let custom_app_fmt = register_fmt("Kosha_KeepCustomFormat_Test");
        if custom_app_fmt != 0 {
            assert!(!should_skip_format(custom_app_fmt));
        }
    }

    #[test]
    fn multi_format_clipboard_round_trip_if_unlocked() {
        let owner = win_util::create_daemon_control_window();
        assert_ne!(owner, 0);

        if let Err(err) = can_open_clipboard_for_test(owner) {
            win_util::destroy_window(owner);
            if err == ERROR_ACCESS_DENIED {
                // Desktop is locked in headless/lock-screen state; skip live clipboard access
                return;
            }
            panic!("Unexpected OpenClipboard error: {err}");
        }

        let outer_original = ClipboardSnapshot::capture();
        let custom_fmt = register_fmt("Kosha_SelfTest_CustomBin");
        let custom_payload = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02, 0x7F, 0x80];
        let orig_unicode = "Asli: Halo Kosha © AndaruStudio\r\nBaris 2";

        let mut multi = ClipboardSnapshot::from_plain_text(orig_unicode);
        if custom_fmt != 0 {
            multi.add_format(custom_fmt, custom_payload.clone());
        }

        assert!(multi.write_to_clipboard(owner, false));
        let inner_backup = ClipboardSnapshot::capture();
        assert!(inner_backup.capture_succeeded);

        assert!(clear_clipboard_win32());
        assert_eq!(unsafe { CountClipboardFormats() }, 0);

        let temp_slot = ClipboardSnapshot::from_plain_text("KOSHA_TEMP_SLOT");
        assert!(temp_slot.write_to_clipboard(owner, false));

        inner_backup.restore(owner);
        let after_restore = ClipboardSnapshot::capture();
        assert_eq!(
            after_restore.get_plain_text().as_deref(),
            Some(orig_unicode)
        );
        if custom_fmt != 0 {
            assert_eq!(
                after_restore.get_format_bytes(custom_fmt),
                Some(custom_payload.as_slice())
            );
        }

        outer_original.restore(owner);
        win_util::destroy_window(owner);
    }
}
