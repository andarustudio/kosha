use crate::app_info;
use crate::config::AppConfig;
use crate::engine::{ClipboardEngineManager, EngineCommand};
use crate::ipc::IpcServer;
use crate::tray::{TrayAction, TrayController, TrayState};
use crate::win_util::{self, POLL_TIMER_ID};
use std::process::Child;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, SetTimer, TranslateMessage,
};

pub fn run_daemon(start_minimized: bool) {
    let Some(_instance_guard) =
        win_util::SingleInstanceGuard::acquire(app_info::SINGLE_INSTANCE_MUTEX)
    else {
        let _ = win_util::notify_existing_daemon_open_ui();
        return;
    };

    let config = AppConfig::load();
    let control_hwnd = win_util::create_daemon_control_window();
    let mut engine = ClipboardEngineManager::new(control_hwnd, config);
    let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>();

    let daemon_shutdown = Arc::new(AtomicBool::new(false));
    let mut ipc_server = match IpcServer::start(
        control_hwnd,
        Arc::clone(&engine.shared),
        cmd_tx,
        Arc::clone(&daemon_shutdown),
    ) {
        Ok(s) => s,
        Err(_) => {
            engine.shutdown();
            win_util::destroy_window(control_hwnd);
            return;
        }
    };

    let mut tray = TrayController::new().ok();
    let mut ui_child: Option<Child> = None;

    if !start_minimized {
        launch_or_focus_ui(&mut ui_child, ipc_server.port, &ipc_server.token, false);
    }

    let timer_hwnd = if control_hwnd != 0 {
        control_hwnd as HWND
    } else {
        null_mut()
    };
    let poll_timer = unsafe { SetTimer(timer_hwnd, POLL_TIMER_ID, 150, None) };

    let mut last_tray_sync = Instant::now() - Duration::from_secs(5);
    let mut last_privacy_check = Instant::now();
    let mut flash_active = false;
    let mut msg: MSG = unsafe { std::mem::zeroed() };

    while !daemon_shutdown.load(Ordering::Relaxed) {
        let ret = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
        if ret <= 0 {
            break;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if daemon_shutdown.load(Ordering::Relaxed) {
            break;
        }

        for hk_id in win_util::take_pending_hotkeys() {
            engine.handle_hotkey(hk_id);
        }

        if engine.take_pending_tray_flash() {
            if let Some(t) = &mut tray {
                let tooltip = format!(
                    "{} v{} — Tersimpan / Tertempel",
                    app_info::APP_NAME,
                    app_info::VERSION
                );
                t.update_status(TrayState::FlashSuccess, &tooltip);
            }
            flash_active = true;
            if control_hwnd != 0 {
                unsafe {
                    SetTimer(timer_hwnd, win_util::FLASH_TIMER_ID, 350, None);
                }
            }
        }

        if win_util::take_restore_timer_fired() {
            engine.flush_pending_restore();
        }

        if win_util::take_flash_timer_fired() {
            if control_hwnd != 0 {
                unsafe {
                    let _ = KillTimer(timer_hwnd, win_util::FLASH_TIMER_ID);
                }
            }
            flash_active = false;
            last_tray_sync = Instant::now() - Duration::from_secs(5);
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            engine.process_command(cmd);
        }

        if last_privacy_check.elapsed() >= Duration::from_secs(5) {
            last_privacy_check = Instant::now();
            engine.check_auto_clear_idle();
        }

        let sig = win_util::take_daemon_window_signal();
        if sig == 1 {
            launch_or_focus_ui(&mut ui_child, ipc_server.port, &ipc_server.token, false);
        } else if sig == 2 {
            launch_or_focus_ui(&mut ui_child, ipc_server.port, &ipc_server.token, true);
        }

        if let Some(t) = &mut tray {
            for action in t.poll_actions() {
                match action {
                    TrayAction::OpenUi { open_about } => {
                        launch_or_focus_ui(
                            &mut ui_child,
                            ipc_server.port,
                            &ipc_server.token,
                            open_about,
                        );
                    }
                    TrayAction::TogglePause => {
                        let next = !engine.is_paused();
                        engine.process_command(EngineCommand::SetPaused(next));
                    }
                    TrayAction::ClearAllSlots => {
                        engine.process_command(EngineCommand::ClearAllSlots);
                    }
                    TrayAction::ExitDaemon => {
                        daemon_shutdown.store(true, Ordering::SeqCst);
                    }
                }
            }

            if !flash_active && last_tray_sync.elapsed() >= Duration::from_millis(600) {
                last_tray_sync = Instant::now();
                let state = if engine.is_paused() {
                    TrayState::Paused
                } else if engine.registration_error_count() > 0 {
                    TrayState::Conflict
                } else {
                    TrayState::Active
                };
                let tooltip = match state {
                    TrayState::Paused => format!(
                        "{} v{} — Dijeda",
                        app_info::APP_NAME,
                        app_info::VERSION
                    ),
                    TrayState::Conflict => format!(
                        "{} v{} — {} shortcut bentrok",
                        app_info::APP_NAME,
                        app_info::VERSION,
                        engine.registration_error_count()
                    ),
                    TrayState::Active | TrayState::FlashSuccess => format!(
                        "{} v{} — Aktif ({} slot)",
                        app_info::APP_NAME,
                        app_info::VERSION,
                        engine.slot_count()
                    ),
                };
                t.update_status(state, &tooltip);
            }
        }
    }

    if poll_timer != 0 {
        unsafe {
            let _ = KillTimer(timer_hwnd, poll_timer);
        }
    }
    if flash_active && control_hwnd != 0 {
        unsafe {
            let _ = KillTimer(timer_hwnd, win_util::FLASH_TIMER_ID);
        }
    }
    if let Some(mut child) = ui_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    drop(tray);
    ipc_server.shutdown();
    engine.shutdown();
    win_util::destroy_window(control_hwnd);
}

fn launch_or_focus_ui(
    ui_child: &mut Option<Child>,
    port: u16,
    token: &str,
    open_about: bool,
) {
    if let Some(child) = ui_child.as_mut() {
        match child.try_wait() {
            Ok(None) => {
                if win_util::activate_existing_ui_window() {
                    return;
                }
            }
            _ => {
                *ui_child = None;
            }
        }
    }

    let Ok(exe) = std::env::current_exe() else {
        return;
    };

    let mut cmd = std::process::Command::new(exe);
    cmd.env(app_info::IPC_TOKEN_ENV, token);
    cmd.args(["--ui", "--port", &port.to_string()]);
    if open_about {
        cmd.arg("--about");
    }
    if let Ok(child) = cmd.spawn() {
        *ui_child = Some(child);
    }
}
