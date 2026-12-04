use crate::app_info;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Active,
    FlashSuccess,
    Conflict,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenUi { open_about: bool },
    TogglePause,
    ClearAllSlots,
    ExitDaemon,
}

pub struct TrayController {
    tray_icon: TrayIcon,
    icon_active: Icon,
    icon_flash: Icon,
    icon_conflict: Icon,
    icon_paused: Icon,
    last_state: TrayState,
    last_tooltip: String,
    id_open: MenuId,
    id_toggle: MenuId,
    id_clear_all: MenuId,
    id_about: MenuId,
    id_exit: MenuId,
}

impl TrayController {
    pub fn new() -> Result<Self, String> {
        let base_rgba = decode_base_32x32_rgba()?;
        let icon_active = build_icon_from_base(&base_rgba, TrayState::Active)?;
        let icon_flash = build_icon_from_base(&base_rgba, TrayState::FlashSuccess)?;
        let icon_conflict = build_icon_from_base(&base_rgba, TrayState::Conflict)?;
        let icon_paused = build_icon_from_base(&base_rgba, TrayState::Paused)?;

        let item_open = MenuItem::new("Buka Kosha - Multiple Clipboard", true, None);
        let item_toggle = MenuItem::new("Aktifkan / Jeda Shortcut", true, None);
        let item_clear_all = MenuItem::new("Kosongkan Semua Slot", true, None);
        let item_about = MenuItem::new("About", true, None);
        let item_exit = MenuItem::new("Keluar", true, None);

        let id_open = item_open.id().clone();
        let id_toggle = item_toggle.id().clone();
        let id_clear_all = item_clear_all.id().clone();
        let id_about = item_about.id().clone();
        let id_exit = item_exit.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&item_open);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_toggle);
        let _ = menu.append(&item_clear_all);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item_about);
        let _ = menu.append(&item_exit);

        let tooltip = format!(
            "{} v{} — By {}",
            app_info::APP_NAME,
            app_info::VERSION,
            app_info::AUTHOR
        );
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(&tooltip)
            .with_icon(icon_active.clone())
            .build()
            .map_err(|e| format!("Gagal membuat system tray icon: {e}"))?;

        Ok(Self {
            tray_icon,
            icon_active,
            icon_flash,
            icon_conflict,
            icon_paused,
            last_state: TrayState::Active,
            last_tooltip: tooltip,
            id_open,
            id_toggle,
            id_clear_all,
            id_about,
            id_exit,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        let tray_rx = TrayIconEvent::receiver();
        while let Ok(ev) = tray_rx.try_recv() {
            match ev {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    actions.push(TrayAction::OpenUi { open_about: false });
                }
                _ => {}
            }
        }

        let menu_rx = MenuEvent::receiver();
        while let Ok(ev) = menu_rx.try_recv() {
            if ev.id == self.id_open {
                actions.push(TrayAction::OpenUi { open_about: false });
            } else if ev.id == self.id_toggle {
                actions.push(TrayAction::TogglePause);
            } else if ev.id == self.id_clear_all {
                actions.push(TrayAction::ClearAllSlots);
            } else if ev.id == self.id_about {
                actions.push(TrayAction::OpenUi { open_about: true });
            } else if ev.id == self.id_exit {
                actions.push(TrayAction::ExitDaemon);
            }
        }

        actions
    }

    pub fn update_status(&mut self, state: TrayState, tooltip: &str) {
        if state != self.last_state {
            let icon = match state {
                TrayState::Active => self.icon_active.clone(),
                TrayState::FlashSuccess => self.icon_flash.clone(),
                TrayState::Conflict => self.icon_conflict.clone(),
                TrayState::Paused => self.icon_paused.clone(),
            };
            let _ = self.tray_icon.set_icon(Some(icon));
            self.last_state = state;
        }
        if tooltip != self.last_tooltip {
            let _ = self.tray_icon.set_tooltip(Some(tooltip));
            self.last_tooltip = tooltip.to_string();
        }
    }
}

pub fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(app_info::APP_ICON_PNG_BYTES).ok()?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn decode_base_32x32_rgba() -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(app_info::APP_ICON_PNG_BYTES)
        .map_err(|e| format!("Gagal memuat ikon PNG: {e}"))?;
    let resized = img.resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
    Ok(resized.to_rgba8().into_raw())
}

fn build_icon_from_base(base_rgba: &[u8], state: TrayState) -> Result<Icon, String> {
    let raw = apply_status_badge(base_rgba, state);
    Icon::from_rgba(raw, 32, 32).map_err(|e| format!("Gagal membuat RGBA tray icon: {e}"))
}

fn apply_status_badge(base_rgba: &[u8], state: TrayState) -> Vec<u8> {
    let mut raw = base_rgba.to_vec();

    if state == TrayState::Paused {
        for px in raw.chunks_exact_mut(4) {
            if px[3] > 0 {
                let lum = (px[0] as f32 * 0.299 + px[1] as f32 * 0.587 + px[2] as f32 * 0.114)
                    .clamp(0.0, 255.0);
                px[0] = ((px[0] as f32 * 0.55) + (lum * 0.45)).round() as u8;
                px[1] = ((px[1] as f32 * 0.55) + (lum * 0.45)).round() as u8;
                px[2] = ((px[2] as f32 * 0.55) + (lum * 0.45)).round() as u8;
                px[3] = ((px[3] as f32) * 0.85).round() as u8;
            }
        }
    } else if state == TrayState::FlashSuccess {
        for px in raw.chunks_exact_mut(4) {
            if px[3] > 0 {
                px[0] = ((px[0] as u16) + 28).min(255) as u8;
                px[1] = ((px[1] as u16) + 48).min(255) as u8;
                px[2] = ((px[2] as u16) + 56).min(255) as u8;
            }
        }
    }

    let dot_color: [u8; 3] = match state {
        TrayState::Active => [16, 185, 129],       // #10B981 emerald
        TrayState::FlashSuccess => [14, 165, 233], // #0EA5E9 bright sky-cyan
        TrayState::Conflict => [245, 158, 11],     // #F59E0B amber
        TrayState::Paused => [148, 163, 184],      // #94A3B8 slate
    };
    let (dot_r, ring_r) = if state == TrayState::FlashSuccess {
        (5.0_f32, 6.5_f32)
    } else {
        (4.3_f32, 5.8_f32)
    };

    let cx = 25.0_f32;
    let cy = 25.0_f32;
    for y in 16..32 {
        for x in 16..32 {
            let dx = (x as f32 + 0.5) - cx;
            let dy = (y as f32 + 0.5) - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * 32 + x) * 4;
            if dist <= dot_r {
                raw[idx] = dot_color[0];
                raw[idx + 1] = dot_color[1];
                raw[idx + 2] = dot_color[2];
                raw[idx + 3] = 255;
            } else if dist <= ring_r {
                raw[idx] = 255;
                raw[idx + 1] = 255;
                raw[idx + 2] = 255;
                raw[idx + 3] = 255;
            }
        }
    }

    raw
}
