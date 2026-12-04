#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_info;
mod autostart;
mod clipboard;
mod config;
mod daemon;
mod engine;
mod icons;
mod ipc;
mod tray;
mod ui;
mod win_util;

use config::AppConfig;
use eframe::egui;
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;
use ipc::IpcClient;
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--diagnostics") {
        win_util::attach_parent_console();
        run_diagnostics();
        return;
    }

    if args.iter().any(|a| a == "--ui") {
        let port = parse_arg_value(&args, "--port").and_then(|v| v.parse::<u16>().ok());
        let token = std::env::var(app_info::IPC_TOKEN_ENV)
            .ok()
            .filter(|t| !t.is_empty())
            .or_else(|| parse_arg_value(&args, "--token"));
        let open_about = args.iter().any(|a| a == "--about");
        if let (Some(port), Some(token)) = (port, token) {
            run_ui_process(port, token, open_about);
        }
        return;
    }

    let start_minimized = args.iter().any(|a| {
        let t = a.trim();
        t.eq_ignore_ascii_case("--minimized")
            || t.eq_ignore_ascii_case("/minimized")
            || t.eq_ignore_ascii_case("--autostart")
            || t.eq_ignore_ascii_case("--tray")
    });
    daemon::run_daemon(start_minimized);
}

fn parse_arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find_map(|w| if w[0] == flag { Some(w[1].clone()) } else { None })
}

fn run_ui_process(port: u16, token: String, open_about: bool) {
    let ipc = IpcClient::new(port, token);

    let mut initial_state = None;
    for _ in 0..20 {
        if let Ok(st) = ipc.fetch_state() {
            initial_state = Some(st);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let Some(initial_state) = initial_state else {
        return;
    };

    let icon_data = tray::load_window_icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([860.0, 620.0])
        .with_min_inner_size([700.0, 500.0]);

    if let Some(icon) = icon_data {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        vsync: true,
        multisampling: 0,
        dithering: false,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_configuration(),
        centered: true,
        ..Default::default()
    };

    let title = app_info::title_with_version();
    let _ = eframe::run_native(
        &title,
        native_options,
        Box::new(move |cc| {
            Ok(Box::new(ui::KoshaApp::new(
                cc,
                ipc,
                initial_state,
                open_about,
            )))
        }),
    );
}

fn select_best_windows_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    let best = adapters
        .iter()
        .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
        .min_by_key(|a| {
            let info = a.get_info();
            match (info.backend, info.device_type) {
                (wgpu::Backend::Dx12, wgpu::DeviceType::IntegratedGpu) => 0u8,
                (wgpu::Backend::Dx12, wgpu::DeviceType::DiscreteGpu) => 1u8,
                (wgpu::Backend::Dx12, _) => 2u8,
                (wgpu::Backend::Vulkan, wgpu::DeviceType::IntegratedGpu) => 3u8,
                (wgpu::Backend::Vulkan, _) => 4u8,
                _ => 5u8,
            }
        });

    best.cloned()
        .ok_or_else(|| "Tidak ditemukan adapter GPU DirectX 12 / Vulkan yang kompatibel.".to_string())
}

fn build_wgpu_configuration() -> WgpuConfiguration {
    WgpuConfiguration {
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: Some(2),
        wgpu_setup: WgpuSetup::CreateNew(WgpuSetupCreateNew {
            instance_descriptor: wgpu::InstanceDescriptor {
                backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
                flags: wgpu::InstanceFlags::empty(),
                backend_options: wgpu::BackendOptions::default(),
            },
            power_preference: wgpu::PowerPreference::LowPower,
            native_adapter_selector: Some(Arc::new(select_best_windows_adapter)),
            device_descriptor: Arc::new(|_adapter| wgpu::DeviceDescriptor {
                label: Some("kosha-wgpu-device"),
                required_features: wgpu::Features::default(),
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: 8192,
                    ..wgpu::Limits::default()
                },
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            }),
            trace_path: None,
        }),
        ..Default::default()
    }
}

fn run_diagnostics() {
    let cfg = AppConfig::load();
    let elevated = win_util::is_elevated();
    let auto_st = autostart::get_status();

    let wgpu_instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::empty(),
        backend_options: wgpu::BackendOptions::default(),
    });
    let adapters = wgpu_instance.enumerate_adapters(wgpu::Backends::DX12 | wgpu::Backends::VULKAN);
    let renderer_desc = match select_best_windows_adapter(&adapters, None) {
        Ok(adapter) => {
            let info = adapter.get_info();
            format!(
                "wgpu {:?} ({}, {:?})",
                info.backend, info.name, info.device_type
            )
        }
        Err(e) => format!("wgpu error: {e}"),
    };

    println!("=== {} v{} ===", app_info::APP_NAME, app_info::VERSION);
    println!("Website   : {}", app_info::WEBSITE_URL);
    println!("Renderer  : {renderer_desc}");
    println!(
        "Privilege : {}",
        if elevated {
            "Administrator (Elevated)"
        } else {
            "Standard User"
        }
    );
    println!("Autostart : {}", auto_st.label());
    if let Some(detail) = auto_st.detail() {
        println!("AutoCmd   : {detail}");
    }
    let mode_tag = if AppConfig::is_portable_active() {
        "Portable"
    } else {
        "AppData Fallback"
    };
    println!(
        "Config    : {} ({})",
        AppConfig::config_path().display(),
        mode_tag
    );
    println!(
        "Privacy   : AutoClear={} mnt | Excluded=[{}]",
        cfg.auto_clear_minutes,
        cfg.format_excluded_apps_csv()
    );
    println!(
        "MemoryCap : {}",
        if cfg.max_slot_memory_mb == 0 {
            "Tanpa Batas".to_string()
        } else {
            format!("{} MB / slot", cfg.max_slot_memory_mb)
        }
    );
    println!(
        "Compat    : Shift+Ins={} (+{} ms) | Apps=[{}]",
        cfg.compat_mode_enabled,
        cfg.compat_extra_restore_delay_ms,
        cfg.format_compat_apps_csv()
    );
    println!(
        "Feedback  : TrayFlash={} | AudioBeep={}",
        cfg.tray_flash_feedback, cfg.audio_feedback
    );
    println!("Slots     : {}", cfg.slots.len());
    for s in &cfg.slots {
        println!(
            "  - {} | Copy: {} | Paste: {} | Mode: {} | Transform: {}",
            s.name,
            s.copy_hotkey.format_display(),
            s.paste_hotkey.format_display(),
            s.paste_mode.label(),
            s.text_transform.label()
        );
    }

    let owner = win_util::create_daemon_control_window();
    match clipboard::can_open_clipboard_for_test(owner) {
        Ok(()) => println!("Clipboard : OpenClipboard OK"),
        Err(err) => println!("Clipboard : OpenClipboard err={err}"),
    }
    win_util::destroy_window(owner);
}
