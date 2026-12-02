use crate::app_info;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WRITE, REG_SZ,
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW,
    GetForegroundWindow, HWND_MESSAGE, PostMessageW, RegisterClassW, SW_RESTORE, SW_SHOW,
    SW_SHOWNORMAL, SetForegroundWindow, ShowWindow, WM_HOTKEY, WM_TIMER, WNDCLASSW,
};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const WM_KOSHA_OPEN_UI: u32 = 0x8001;
pub const WM_KOSHA_OPEN_ABOUT: u32 = 0x8002;
pub const WM_KOSHA_IPC_CMD: u32 = 0x8003;
pub const POLL_TIMER_ID: usize = 1;
pub const RESTORE_TIMER_ID: usize = 2;
pub const FLASH_TIMER_ID: usize = 3;

static DAEMON_SIGNAL: AtomicU8 = AtomicU8::new(0);
static RESTORE_TIMER_FIRED: AtomicBool = AtomicBool::new(false);
static FLASH_TIMER_FIRED: AtomicBool = AtomicBool::new(false);
static HOTKEY_QUEUE: Mutex<VecDeque<i32>> = Mutex::new(VecDeque::new());

pub fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

pub fn hidden_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut return_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

pub fn restart_as_admin(args: &[&str]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Gagal membaca path exe: {e}"))?;
    let exe_str = exe.to_string_lossy().to_string();
    let params = args.join(" ");

    let verb_w = to_wide("runas");
    let file_w = to_wide(&exe_str);
    let params_w = to_wide(&params);

    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            if params.is_empty() {
                null()
            } else {
                params_w.as_ptr()
            },
            null(),
            SW_SHOWNORMAL,
        )
    };

    if (res as isize) <= 32 {
        return Err("Permintaan hak Administrator dibatalkan atau gagal.".to_string());
    }
    Ok(())
}

pub fn open_url(url: &str) -> Result<(), String> {
    let verb_w = to_wide("open");
    let url_w = to_wide(url);
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb_w.as_ptr(),
            url_w.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err(format!("Gagal membuka browser untuk {url}"));
    }
    Ok(())
}

pub fn open_folder(dir: &Path) -> Result<(), String> {
    let _ = std::fs::create_dir_all(dir);
    let verb_w = to_wide("explore");
    let path_str = dir.to_string_lossy();
    let path_w = to_wide(&path_str);
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err("Gagal membuka folder konfigurasi.".to_string());
    }
    Ok(())
}

pub fn activate_existing_ui_window() -> bool {
    let title = app_info::title_with_version();
    let title_w = to_wide(&title);
    unsafe {
        let hwnd = FindWindowW(null(), title_w.as_ptr());
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

pub fn notify_existing_daemon_open_ui() -> bool {
    if activate_existing_ui_window() {
        return true;
    }
    let class_w = to_wide(app_info::DAEMON_WND_CLASS);
    let title_w = to_wide(app_info::DAEMON_WND_TITLE);
    unsafe {
        let hwnd = FindWindowExW(HWND_MESSAGE, null_mut(), class_w.as_ptr(), title_w.as_ptr());
        if !hwnd.is_null() {
            PostMessageW(hwnd, WM_KOSHA_OPEN_UI, 0, 0);
            return true;
        }
    }
    false
}

pub fn notify_daemon_ipc_cmd(control_hwnd: isize) {
    if control_hwnd != 0 {
        unsafe {
            let _ = PostMessageW(control_hwnd as HWND, WM_KOSHA_IPC_CMD, 0, 0);
        }
    }
}

unsafe extern "system" fn daemon_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY => {
            if let Ok(mut q) = HOTKEY_QUEUE.lock() {
                q.push_back(wparam as i32);
            }
            0
        }
        WM_TIMER => {
            if wparam == RESTORE_TIMER_ID {
                RESTORE_TIMER_FIRED.store(true, Ordering::SeqCst);
            } else if wparam == FLASH_TIMER_ID {
                FLASH_TIMER_FIRED.store(true, Ordering::SeqCst);
            }
            0
        }
        WM_KOSHA_OPEN_UI => {
            DAEMON_SIGNAL.store(1, Ordering::SeqCst);
            0
        }
        WM_KOSHA_OPEN_ABOUT => {
            DAEMON_SIGNAL.store(2, Ordering::SeqCst);
            0
        }
        WM_KOSHA_IPC_CMD => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn create_daemon_control_window() -> isize {
    let class_w = to_wide(app_info::DAEMON_WND_CLASS);
    let title_w = to_wide(app_info::DAEMON_WND_TITLE);
    unsafe {
        let hinst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(daemon_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_w.as_ptr(),
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_w.as_ptr(),
            title_w.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            hinst,
            null(),
        );
        hwnd as isize
    }
}

pub fn destroy_window(hwnd: isize) {
    if hwnd != 0 {
        unsafe {
            let _ = DestroyWindow(hwnd as HWND);
        }
    }
}

pub fn take_daemon_window_signal() -> u8 {
    DAEMON_SIGNAL.swap(0, Ordering::SeqCst)
}

pub fn take_pending_hotkeys() -> Vec<i32> {
    let mut items = Vec::new();
    if let Ok(mut q) = HOTKEY_QUEUE.lock() {
        while let Some(id) = q.pop_front() {
            items.push(id);
        }
    }
    items
}

pub fn take_restore_timer_fired() -> bool {
    RESTORE_TIMER_FIRED.swap(false, Ordering::SeqCst)
}

pub fn take_flash_timer_fired() -> bool {
    FLASH_TIMER_FIRED.swap(false, Ordering::SeqCst)
}

#[link(name = "kernel32")]
extern "system" {
    fn Beep(dw_freq: u32, dw_duration: u32) -> i32;
}

pub fn play_subtle_feedback_sound(is_paste: bool) {
    let freq = if is_paste { 1046 } else { 880 };
    let _ = std::thread::Builder::new()
        .name("kosha-beep".to_string())
        .spawn(move || unsafe {
            let _ = Beep(freq, 32);
        });
}

const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_EXPLORER: u32 = 0x0008_0000;

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: HWND,
    h_instance: isize,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: isize,
    lp_template_name: *const u16,
    pv_reserved: *mut core::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
extern "system" {
    fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> i32;
}

fn json_filter_wide() -> Vec<u16> {
    "File Konfigurasi JSON (*.json)\0*.json\0Semua File (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect()
}

pub fn pick_save_json_path(default_filename: &str) -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 1024];
    let def_w: Vec<u16> = OsStr::new(default_filename).encode_wide().collect();
    let copy_len = def_w.len().min(file_buf.len().saturating_sub(1));
    file_buf[..copy_len].copy_from_slice(&def_w[..copy_len]);

    let filter_w = json_filter_wide();
    let title_w = to_wide("Ekspor Konfigurasi Kosha");
    let def_ext_w = to_wide("json");

    let mut ofn: OpenFileNameW = unsafe { std::mem::zeroed() };
    ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
    ofn.hwnd_owner = unsafe { GetForegroundWindow() };
    ofn.lpstr_filter = filter_w.as_ptr();
    ofn.n_filter_index = 1;
    ofn.lpstr_file = file_buf.as_mut_ptr();
    ofn.n_max_file = file_buf.len() as u32;
    ofn.lpstr_title = title_w.as_ptr();
    ofn.lpstr_def_ext = def_ext_w.as_ptr();
    ofn.flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) } != 0;
    if !ok {
        return None;
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let path_str = String::from_utf16_lossy(&file_buf[..end]);
    if path_str.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

pub fn pick_open_json_path() -> Option<PathBuf> {
    let mut file_buf = vec![0u16; 1024];
    let filter_w = json_filter_wide();
    let title_w = to_wide("Impor Konfigurasi Kosha");
    let def_ext_w = to_wide("json");

    let mut ofn: OpenFileNameW = unsafe { std::mem::zeroed() };
    ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
    ofn.hwnd_owner = unsafe { GetForegroundWindow() };
    ofn.lpstr_filter = filter_w.as_ptr();
    ofn.n_filter_index = 1;
    ofn.lpstr_file = file_buf.as_mut_ptr();
    ofn.n_max_file = file_buf.len() as u32;
    ofn.lpstr_title = title_w.as_ptr();
    ofn.lpstr_def_ext = def_ext_w.as_ptr();
    ofn.flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) } != 0;
    if !ok {
        return None;
    }
    let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let path_str = String::from_utf16_lossy(&file_buf[..end]);
    if path_str.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    pub fn acquire(mutex_name: &str) -> Option<Self> {
        let name_w = to_wide(mutex_name);
        unsafe {
            let handle = CreateMutexW(null(), 1, name_w.as_ptr());
            if handle.is_null() {
                return Some(Self { handle: null_mut() });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

pub fn reg_read_string(root_hklm: bool, subkey: &str, value_name: &str) -> Option<String> {
    let root: HKEY = if root_hklm {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);

    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut buf_bytes: Vec<u8> = vec![0; 1024];
        let mut buf_len: u32 = buf_bytes.len() as u32;
        let mut val_type: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            null_mut(),
            &mut val_type,
            buf_bytes.as_mut_ptr(),
            &mut buf_len,
        );
        RegCloseKey(hkey);
        if status != 0 || buf_len < 2 {
            return None;
        }
        let u16_slice = std::slice::from_raw_parts(
            buf_bytes.as_ptr() as *const u16,
            (buf_len as usize) / 2,
        );
        let end = u16_slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_slice.len());
        Some(String::from_utf16_lossy(&u16_slice[..end]))
    }
}

pub fn reg_write_hkcu_string(subkey: &str, value_name: &str, data: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    let data_w = to_wide(data);

    unsafe {
        let mut hkey: HKEY = null_mut();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_WRITE | KEY_SET_VALUE,
            &mut hkey,
        );
        if rc != 0 {
            return Err(format!("Gagal membuka registry key (kode {rc})"));
        }
        let bytes_len = (data_w.len() * 2) as u32;
        let rc_set = RegSetValueExW(
            hkey,
            value_w.as_ptr(),
            0,
            REG_SZ,
            data_w.as_ptr() as *const u8,
            bytes_len,
        );
        RegCloseKey(hkey);
        if rc_set != 0 {
            return Err(format!("Gagal menulis registry value (kode {rc_set})"));
        }
        Ok(())
    }
}

pub fn reg_delete_hkcu_value(subkey: &str, value_name: &str) -> Result<(), String> {
    let subkey_w = to_wide(subkey);
    let value_w = to_wide(value_name);
    unsafe {
        let mut hkey: HKEY = null_mut();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            KEY_WRITE | KEY_SET_VALUE,
            &mut hkey,
        );
        if rc != 0 {
            return Ok(());
        }
        let rc_del = RegDeleteValueW(hkey, value_w.as_ptr());
        RegCloseKey(hkey);
        if rc_del != 0 && rc_del != 2 {
            return Err(format!("Gagal menghapus registry value (kode {rc_del})"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_file_name_w_struct_size_is_valid() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<OpenFileNameW>(), 152);
        #[cfg(target_pointer_width = "32")]
        assert_eq!(std::mem::size_of::<OpenFileNameW>(), 88);
    }
}
