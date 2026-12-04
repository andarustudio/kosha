use crate::app_info;
use crate::clipboard;
use crate::config::{
    AppConfig, CloseAction, HotkeyBinding, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, SlotConfig,
    SlotPasteMode, SlotTextTransform,
};
use crate::engine::SharedState;
use crate::icons::{LucideIcon, paint_lucide_icon};
use crate::ipc::{IpcClient, IpcCommand};
use crate::win_util;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LWIN, VK_RWIN};

const RADIUS_CARD: u8 = 10;
const RADIUS_CONTROL: u8 = 6;
const BTN_HEIGHT: f32 = 30.0;
const SEG_HEIGHT: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Slots,
    Behavior,
    Program,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordTarget {
    Copy,
    Paste,
}

struct SlotEditorState {
    is_new: bool,
    slot_id: String,
    name: String,
    copy_hotkey: HotkeyBinding,
    paste_hotkey: HotkeyBinding,
    paste_mode: SlotPasteMode,
    text_transform: SlotTextTransform,
    text_content: String,
    initial_preview: String,
    has_non_text_content: bool,
    text_dirty: bool,
    cleared: bool,
    recording: Option<RecordTarget>,
    error_msg: Option<String>,
}

struct Palette {
    bg_app: Color32,
    surface: Color32,
    surface_muted: Color32,
    border: Color32,
    primary: Color32,
    primary_soft: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    success_bg: Color32,
    success_fg: Color32,
    success_solid: Color32,
    warn_bg: Color32,
    warn_fg: Color32,
    danger_bg: Color32,
    danger_fg: Color32,
    toggle_off: Color32,
}

impl Palette {
    fn light() -> Self {
        Self {
            bg_app: Color32::from_rgb(248, 250, 252),
            surface: Color32::WHITE,
            surface_muted: Color32::from_rgb(241, 245, 249),
            border: Color32::from_rgb(226, 232, 240),
            primary: Color32::from_rgb(0, 112, 243),
            primary_soft: Color32::from_rgb(239, 246, 255),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(51, 65, 85),
            text_muted: Color32::from_rgb(100, 116, 139),
            success_bg: Color32::from_rgb(236, 253, 245),
            success_fg: Color32::from_rgb(4, 120, 87),
            success_solid: Color32::from_rgb(16, 185, 129),
            warn_bg: Color32::from_rgb(255, 251, 235),
            warn_fg: Color32::from_rgb(180, 83, 9),
            danger_bg: Color32::from_rgb(254, 242, 242),
            danger_fg: Color32::from_rgb(185, 28, 28),
            toggle_off: Color32::from_rgb(224, 82, 82),
        }
    }

    fn dark() -> Self {
        Self {
            bg_app: Color32::from_rgb(15, 23, 42),
            surface: Color32::from_rgb(30, 41, 59),
            surface_muted: Color32::from_rgb(51, 65, 85),
            border: Color32::from_rgb(71, 85, 105),
            primary: Color32::from_rgb(56, 152, 255),
            primary_soft: Color32::from_rgb(23, 37, 84),
            text_primary: Color32::from_rgb(248, 250, 252),
            text_secondary: Color32::from_rgb(203, 213, 225),
            text_muted: Color32::from_rgb(148, 163, 184),
            success_bg: Color32::from_rgb(6, 78, 59),
            success_fg: Color32::from_rgb(110, 231, 183),
            success_solid: Color32::from_rgb(16, 185, 129),
            warn_bg: Color32::from_rgb(120, 53, 15),
            warn_fg: Color32::from_rgb(253, 230, 138),
            danger_bg: Color32::from_rgb(127, 29, 29),
            danger_fg: Color32::from_rgb(254, 202, 202),
            toggle_off: Color32::from_rgb(185, 56, 56),
        }
    }
}

pub struct KoshaApp {
    ipc: IpcClient,
    shared_state: Arc<Mutex<SharedState>>,
    cmd_tx: Sender<IpcCommand>,
    ipc_stop: Arc<AtomicBool>,
    ipc_handle: Option<JoinHandle<()>>,
    restarting_admin: bool,
    allow_window_close: bool,
    show_close_dialog: bool,
    close_dialog_remember: bool,
    show_reset_confirm: bool,
    active_tab: Tab,
    draft_config: AppConfig,
    excluded_apps_text: String,
    compat_apps_text: String,
    last_tray_config_version: u64,
    app_icon_texture: Option<egui::TextureHandle>,
    studio_logo_texture: Option<egui::TextureHandle>,
    renderer_info: String,
    editor: Option<SlotEditorState>,
    ui_feedback: Option<(bool, String)>,
    last_dark_mode: Option<bool>,
}

impl KoshaApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        ipc: IpcClient,
        initial_state: SharedState,
        open_about: bool,
    ) -> Self {
        install_windows_fonts(&cc.egui_ctx);
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(10.0, 8.0);
            s.spacing.button_padding = Vec2::new(12.0, 6.0);
        });

        let initial_config = initial_state.config.clone();
        let initial_excluded_csv = initial_config.format_excluded_apps_csv();
        let initial_compat_csv = initial_config.format_compat_apps_csv();
        let initial_ver = initial_state.tray_config_version;
        let shared_state = Arc::new(Mutex::new(initial_state));
        let shared_bg = Arc::clone(&shared_state);
        let ipc_bg = ipc.clone();
        let ipc_stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&ipc_stop);
        let (cmd_tx, cmd_rx) = mpsc::channel::<IpcCommand>();
        let ctx_bg = cc.egui_ctx.clone();

        let ipc_handle = thread::Builder::new()
            .name("kosha-ui-ipc".to_string())
            .spawn(move || {
                while !stop_bg.load(Ordering::Relaxed) {
                    let mut had_cmd = false;
                    match cmd_rx.recv_timeout(Duration::from_millis(600)) {
                        Ok(cmd) => {
                            had_cmd = true;
                            let _ = ipc_bg.send_command(cmd);
                            while let Ok(next_cmd) = cmd_rx.try_recv() {
                                let _ = ipc_bg.send_command(next_cmd);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }

                    if stop_bg.load(Ordering::Relaxed) {
                        break;
                    }

                    if let Ok(fresh) = ipc_bg.fetch_state() {
                        let changed = {
                            let mut guard = shared_bg.lock().unwrap();
                            if *guard != fresh {
                                *guard = fresh;
                                true
                            } else {
                                false
                            }
                        };
                        if changed {
                            ctx_bg.request_repaint();
                        }
                    } else if had_cmd {
                        ctx_bg.request_repaint();
                    }
                }
            })
            .ok();

        let app_icon_texture =
            load_texture_from_png(&cc.egui_ctx, "kosha-app-icon", app_info::APP_ICON_PNG_BYTES);
        let studio_logo_texture =
            load_texture_from_png(&cc.egui_ctx, "andarustudio-logo", app_info::LOGO_PNG_BYTES);

        let renderer_info = cc
            .wgpu_render_state
            .as_ref()
            .map(|rs| {
                let info = rs.adapter.get_info();
                let backend = match info.backend {
                    eframe::wgpu::Backend::Dx12 => "DirectX 12",
                    eframe::wgpu::Backend::Vulkan => "Vulkan",
                    eframe::wgpu::Backend::Gl => "OpenGL",
                    _ => "wgpu",
                };
                format!("{backend} ({})", info.name)
            })
            .unwrap_or_else(|| "DirectX 12 (wgpu)".to_string());

        let mut app = Self {
            ipc,
            shared_state,
            cmd_tx,
            ipc_stop,
            ipc_handle,
            restarting_admin: false,
            allow_window_close: false,
            show_close_dialog: false,
            close_dialog_remember: false,
            show_reset_confirm: false,
            active_tab: if open_about { Tab::About } else { Tab::Slots },
            draft_config: initial_config,
            excluded_apps_text: initial_excluded_csv,
            compat_apps_text: initial_compat_csv,
            last_tray_config_version: initial_ver,
            app_icon_texture,
            studio_logo_texture,
            renderer_info,
            editor: None,
            ui_feedback: None,
            last_dark_mode: None,
        };
        app.apply_theme(&cc.egui_ctx);
        app
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.last_dark_mode == Some(self.draft_config.dark_mode) {
            return;
        }
        self.last_dark_mode = Some(self.draft_config.dark_mode);
        let pal = if self.draft_config.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        };

        let mut visuals = if self.draft_config.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        let ctrl_radius = CornerRadius::same(RADIUS_CONTROL);
        visuals.panel_fill = pal.bg_app;
        visuals.window_fill = pal.bg_app;
        visuals.extreme_bg_color = pal.surface;
        visuals.faint_bg_color = pal.surface_muted;
        visuals.widgets.noninteractive.bg_fill = pal.surface;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
        visuals.widgets.noninteractive.corner_radius = ctrl_radius;
        visuals.widgets.inactive.bg_fill = pal.surface_muted;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
        visuals.widgets.inactive.corner_radius = ctrl_radius;
        visuals.widgets.hovered.bg_fill = pal.primary_soft;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.primary);
        visuals.widgets.hovered.corner_radius = ctrl_radius;
        visuals.widgets.hovered.expansion = 0.0_f32;
        visuals.widgets.active.bg_fill = pal.primary;
        visuals.widgets.active.corner_radius = ctrl_radius;
        visuals.widgets.active.expansion = 0.0_f32;
        visuals.widgets.open.corner_radius = ctrl_radius;
        visuals.widgets.open.expansion = 0.0_f32;
        visuals.selection.bg_fill = pal.primary;
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        ctx.set_visuals(visuals);
    }

    fn commit_config(&mut self) {
        self.draft_config.sanitize();
        let _ = self
            .cmd_tx
            .send(IpcCommand::UpdateConfig(self.draft_config.clone()));
    }

    fn send_cmd(&self, cmd: IpcCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    fn open_new_slot_editor(&mut self) {
        let next_idx = self.draft_config.slots.len() + 1;
        let id = format!(
            "slot-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(next_idx as u128)
        );
        self.editor = Some(SlotEditorState {
            is_new: true,
            slot_id: id,
            name: format!("Special {next_idx}"),
            copy_hotkey: HotkeyBinding::default(),
            paste_hotkey: HotkeyBinding::default(),
            paste_mode: SlotPasteMode::FollowGlobal,
            text_transform: SlotTextTransform::None,
            text_content: String::new(),
            initial_preview: "(Kosong)".to_string(),
            has_non_text_content: false,
            text_dirty: false,
            cleared: false,
            recording: None,
            error_msg: None,
        });
        self.send_cmd(IpcCommand::SuspendHotkeys(true));
    }

    fn open_edit_slot_editor(&mut self, slot_cfg: &SlotConfig, preview: &str, plain_text: &str, has_content: bool) {
        let has_non_text = has_content && plain_text.is_empty();
        self.editor = Some(SlotEditorState {
            is_new: false,
            slot_id: slot_cfg.id.clone(),
            name: slot_cfg.name.clone(),
            copy_hotkey: slot_cfg.copy_hotkey.clone(),
            paste_hotkey: slot_cfg.paste_hotkey.clone(),
            paste_mode: slot_cfg.paste_mode,
            text_transform: slot_cfg.text_transform,
            text_content: plain_text.to_string(),
            initial_preview: preview.to_string(),
            has_non_text_content: has_non_text,
            text_dirty: false,
            cleared: false,
            recording: None,
            error_msg: None,
        });
        self.send_cmd(IpcCommand::SuspendHotkeys(true));
    }

    fn close_editor(&mut self) {
        self.editor = None;
        self.send_cmd(IpcCommand::SuspendHotkeys(false));
    }

    fn close_window_now(&mut self, ctx: &egui::Context) {
        self.allow_window_close = true;
        self.show_close_dialog = false;
        request_immediate_viewport_close(ctx);
    }

    fn persist_close_choice(&mut self, action: CloseAction) {
        self.draft_config.close_action = action;
        self.draft_config.minimize_to_tray_on_close =
            matches!(action, CloseAction::MinimizeToTray);
        self.draft_config.sanitize();
        let _ = self
            .ipc
            .send_command(IpcCommand::UpdateConfig(self.draft_config.clone()));
    }

    fn render_close_dialog(&mut self, ctx: &egui::Context, pal: &Palette) {
        if !self.show_close_dialog {
            return;
        }
        render_modal_backdrop(ctx, "kosha_close_backdrop");

        egui::Window::new("Tutup Jendela")
            .id(egui::Id::new("kosha_close_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .max_width(420.0)
            .frame(
                Frame::new()
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(RADIUS_CARD))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Pilih aksi saat tombol tutup (X) ditekan:")
                        .size(13.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Masuk System Tray menjaga shortcut Copy/Paste tetap aktif di latar belakang dengan konsumsi RAM minimal.",
                    )
                    .size(12.0)
                    .color(pal.text_secondary),
                );
                ui.add_space(12.0);
                toggle_row(
                    ui,
                    pal,
                    &mut self.close_dialog_remember,
                    "Jadikan default dan jangan tanyakan lagi",
                );
                ui.label(
                    RichText::new("Anda dapat mengubah pilihan ini di tab Pengaturan Program")
                        .size(11.0)
                        .color(pal.text_muted),
                );
                ui.add_space(14.0);
                centered_row(ui, BTN_HEIGHT, |ui| {
                    if primary_button(ui, pal, "Masuk System Tray", 148.0).clicked() {
                        if self.close_dialog_remember {
                            self.persist_close_choice(CloseAction::MinimizeToTray);
                        }
                        self.close_window_now(ctx);
                    }
                    if danger_button(ui, pal, "Tutup Aplikasi", 122.0).clicked() {
                        if self.close_dialog_remember {
                            self.persist_close_choice(CloseAction::ExitApp);
                        }
                        let _ = self.ipc.send_command(IpcCommand::ShutdownDaemon);
                        self.close_window_now(ctx);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(ui, pal, "Batal", 76.0).clicked() {
                            self.show_close_dialog = false;
                        }
                    });
                });
            });
    }

    fn render_reset_confirm_dialog(&mut self, ctx: &egui::Context, pal: &Palette) {
        if !self.show_reset_confirm {
            return;
        }
        render_modal_backdrop(ctx, "kosha_reset_backdrop");

        egui::Window::new("Konfirmasi Reset Default")
            .id(egui::Id::new("kosha_reset_modal"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .max_width(430.0)
            .frame(
                Frame::new()
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(RADIUS_CARD))
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Kembalikan pengaturan & slot ke bawaan awal?")
                        .size(13.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add_space(8.0);
                let box_w = ui.available_width();
                Frame::new()
                    .fill(pal.surface_muted)
                    .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width((box_w - 24.0).max(200.0));
                        for line in [
                            "Slot dikembalikan ke Special 1 (Ctrl+Shift+C/V) dan Special 2 (Ctrl+Alt+C/V)",
                            "Seluruh isi slot yang tersimpan di memori akan dikosongkan",
                            "Pengaturan privasi, batas memori (32 MB), dan kompatibilitas dikembalikan ke default",
                        ] {
                            ui.label(
                                RichText::new(format!("• {line}"))
                                    .size(12.0)
                                    .color(pal.text_secondary),
                            );
                        }
                    });
                ui.add_space(12.0);
                centered_row(ui, BTN_HEIGHT, |ui| {
                    if danger_button(ui, pal, "Ya, Reset Default", 132.0).clicked() {
                        self.send_cmd(IpcCommand::ResetDefaults);
                        self.show_reset_confirm = false;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if secondary_button(ui, pal, "Batal", 80.0).clicked() {
                            self.show_reset_confirm = false;
                        }
                    });
                });
            });
    }
}

fn request_immediate_viewport_close(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    ctx.request_repaint();
}

impl eframe::App for KoshaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.allow_window_close {
            if !ctx.input(|i| i.viewport().close_requested()) {
                request_immediate_viewport_close(ctx);
            }
            return;
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.restarting_admin
            && !self.allow_window_close
        {
            match self.draft_config.close_action {
                CloseAction::Ask => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.close_dialog_remember = false;
                    self.show_close_dialog = true;
                    ctx.request_repaint();
                }
                CloseAction::MinimizeToTray => {
                    self.close_window_now(ctx);
                    return;
                }
                CloseAction::ExitApp => {
                    let _ = self.ipc.send_command(IpcCommand::ShutdownDaemon);
                    self.close_window_now(ctx);
                    return;
                }
            }
        }

        let snapshot = { self.shared_state.lock().unwrap().clone() };
        if snapshot.tray_config_version != self.last_tray_config_version {
            self.last_tray_config_version = snapshot.tray_config_version;
            self.draft_config = snapshot.config.clone();
            self.excluded_apps_text = self.draft_config.format_excluded_apps_csv();
            self.compat_apps_text = self.draft_config.format_compat_apps_csv();
        }

        self.apply_theme(ctx);
        let pal = if self.draft_config.dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        };

        egui::TopBottomPanel::top("header_panel")
            .frame(
                Frame::new()
                    .fill(pal.surface)
                    .inner_margin(Margin::symmetric(18, 12))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                self.render_header(ui, &pal, &snapshot);
            });

        egui::TopBottomPanel::bottom("footer_panel")
            .frame(
                Frame::new()
                    .fill(pal.surface)
                    .inner_margin(Margin::symmetric(16, 8))
                    .stroke(Stroke::new(1.0_f32, pal.border)),
            )
            .show(ctx, |ui| {
                centered_row(ui, 24.0, |ui| {
                    if let Some(logo) = &self.studio_logo_texture {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::new(18.0, 18.0)));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}  •  By {}  •  v{}",
                            app_info::APP_NAME,
                            app_info::AUTHOR,
                            app_info::VERSION,
                        ))
                        .size(11.5)
                        .color(pal.text_muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(&snapshot.last_action_note)
                                .font(FontId::monospace(11.0))
                                .color(pal.text_muted),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(pal.bg_app).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        if let Some((ok, msg)) = &self.ui_feedback.clone() {
                            let (bg, fg) = if *ok {
                                (pal.success_bg, pal.success_fg)
                            } else {
                                (pal.danger_bg, pal.danger_fg)
                            };
                            let banner_outer_w = ui.available_width();
                            Frame::new()
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(CornerRadius::same(RADIUS_CARD))
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_width((banner_outer_w - 28.0).max(200.0));
                                    centered_row(ui, BTN_HEIGHT, |ui| {
                                        ui.label(RichText::new(msg).size(12.5).color(fg).strong());
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if secondary_button(ui, &pal, "Tutup", 72.0)
                                                    .clicked()
                                                {
                                                    self.ui_feedback = None;
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(12.0);
                        }

                        match self.active_tab {
                            Tab::Slots => self.render_slots_tab(ui, &pal, &snapshot),
                            Tab::Behavior => self.render_behavior_tab(ui, &pal),
                            Tab::Program => self.render_program_tab(ui, &pal, &snapshot),
                            Tab::About => self.render_about_tab(ui, &pal, &snapshot),
                        }
                    });
            });

        self.render_slot_editor_modal(ctx, &pal);
        self.render_reset_confirm_dialog(ctx, &pal);
        self.render_close_dialog(ctx, &pal);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.window_fill().to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        if self.editor.is_some() {
            let _ = self.ipc.send_command(IpcCommand::SuspendHotkeys(false));
        }
        self.ipc_stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.ipc_handle.take() {
            let _ = h.join();
        }
    }
}

impl KoshaApp {
    fn render_header(&mut self, ui: &mut egui::Ui, pal: &Palette, snapshot: &SharedState) {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), 36.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                if let Some(tex) = &self.app_icon_texture {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(34.0, 34.0)));
                    ui.add_space(2.0);
                }
                ui.label(
                    RichText::new(app_info::BRAND_NAME)
                        .font(FontId::proportional(18.0))
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(format!("{} • v{}", app_info::SUBTITLE, app_info::VERSION))
                        .size(12.5)
                        .color(pal.text_muted),
                );
                if snapshot.paused {
                    badge(ui, "Dijeda", pal.warn_bg, pal.warn_fg);
                } else if !snapshot.registration_errors.is_empty() {
                    badge(
                        ui,
                        &format!("{} Bentrok", snapshot.registration_errors.len()),
                        pal.danger_bg,
                        pal.danger_fg,
                    );
                } else {
                    badge(
                        ui,
                        &format!("Aktif • {} Slot", snapshot.slots.len()),
                        pal.success_bg,
                        pal.success_fg,
                    );
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme_toggle_button(ui, pal, self.draft_config.dark_mode).clicked() {
                        self.draft_config.dark_mode = !self.draft_config.dark_mode;
                        self.commit_config();
                    }

                    ui.add_space(4.0);

                    let mut active = !snapshot.paused;
                    if pill_toggle(ui, pal, &mut active).changed() {
                        self.send_cmd(IpcCommand::SetPaused(!active));
                    }
                    ui.label(
                        RichText::new(if active { "Aktif" } else { "Jeda" })
                            .size(12.5)
                            .strong()
                            .color(if active { pal.success_fg } else { pal.danger_fg }),
                    );
                });
            },
        );

        ui.add_space(8.0);

        Frame::new()
            .fill(pal.surface_muted)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (tab, icon, label) in [
                        (Tab::Slots, LucideIcon::ClipboardList, "Slot Clipboard"),
                        (Tab::Behavior, LucideIcon::SlidersHorizontal, "Privasi & Paste"),
                        (Tab::Program, LucideIcon::Settings, "Pengaturan Program"),
                        (Tab::About, LucideIcon::Info, "About"),
                    ] {
                        if segmented_tab_button(
                            ui,
                            pal,
                            icon,
                            label,
                            self.active_tab == tab,
                            SEG_HEIGHT,
                        )
                        .clicked()
                        {
                            self.active_tab = tab;
                        }
                    }
                });
            });
    }

    fn render_slots_tab(&mut self, ui: &mut egui::Ui, pal: &Palette, snapshot: &SharedState) {
        if !snapshot.registration_errors.is_empty() {
            let err_outer_w = ui.available_width();
            Frame::new()
                .fill(pal.danger_bg)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(RADIUS_CARD))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width((err_outer_w - 28.0).max(200.0));
                    ui.label(
                        RichText::new(format!(
                            "Bentrok shortcut terdeteksi dengan aplikasi lain: {}",
                            snapshot.registration_errors.join("; ")
                        ))
                        .size(12.0)
                        .strong()
                        .color(pal.danger_fg),
                    );
                });
            ui.add_space(10.0);
        }

        card(ui, pal, |ui| {
            centered_row(ui, BTN_HEIGHT, |ui| {
                ui.label(
                    RichText::new("Daftar Slot Shortcut")
                        .size(14.5)
                        .strong()
                        .color(pal.text_primary),
                );
                if snapshot.total_memory_bytes > 0 {
                    badge(
                        ui,
                        &format!(
                            "RAM Slot: {}",
                            clipboard::format_byte_size(snapshot.total_memory_bytes)
                        ),
                        pal.surface_muted,
                        pal.text_secondary,
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_icon_button(ui, pal, LucideIcon::RotateCcw, "Reset Default", 124.0)
                        .clicked()
                    {
                        self.show_reset_confirm = true;
                    }
                    if secondary_button(ui, pal, "Kosongkan Semua", 132.0).clicked() {
                        self.send_cmd(IpcCommand::ClearAllSlots);
                    }
                    if primary_icon_button(ui, pal, LucideIcon::Plus, "Tambah Slot", 118.0).clicked()
                    {
                        self.open_new_slot_editor();
                    }
                });
            });

            ui.add_space(12.0);

            let can_delete = self.draft_config.slots.len() > 1;
            let mut action_edit: Option<(SlotConfig, String, String, bool)> = None;
            let mut action_clear: Option<String> = None;
            let mut action_delete: Option<String> = None;

            let card_inner_w = ui.available_width();
            for (idx, summary) in snapshot.slots.iter().enumerate() {
                let slot_cfg = self.draft_config.slots.iter().find(|s| s.id == summary.id);
                Frame::new()
                    .fill(pal.surface_muted)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width((card_inner_w - 28.0).max(200.0));
                        centered_row(ui, BTN_HEIGHT, |ui| {
                            ui.label(
                                RichText::new(&summary.name)
                                    .size(13.5)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                            render_keycap_combo(ui, pal, "Copy", &summary.copy_display, pal.primary);
                            render_keycap_combo(
                                ui,
                                pal,
                                "Paste",
                                &summary.paste_display,
                                pal.success_fg,
                            );
                            if let Some(mode_lbl) = summary.paste_mode.short_badge() {
                                let (mbg, mfg) = match summary.paste_mode {
                                    SlotPasteMode::PlainTextOnly => (pal.warn_bg, pal.warn_fg),
                                    _ => (pal.primary_soft, pal.primary),
                                };
                                badge(ui, mode_lbl, mbg, mfg);
                            }
                            if let Some(tf_lbl) = summary.text_transform.short_badge() {
                                badge(ui, tf_lbl, pal.primary_soft, pal.primary);
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if can_delete
                                    && danger_icon_button(ui, pal, LucideIcon::Trash2, "Hapus", 74.0)
                                        .clicked()
                                {
                                    action_delete = Some(summary.id.clone());
                                }
                                ui.add_enabled_ui(summary.has_content, |ui| {
                                    if secondary_button(ui, pal, "Kosongkan", 88.0).clicked() {
                                        action_clear = Some(summary.id.clone());
                                    }
                                });
                                if secondary_icon_button(ui, pal, LucideIcon::Pencil, "Edit", 70.0)
                                    .clicked()
                                {
                                    if let Some(sc) = slot_cfg {
                                        action_edit = Some((
                                            sc.clone(),
                                            summary.preview.clone(),
                                            summary.plain_text.clone(),
                                            summary.has_content,
                                        ));
                                    }
                                }
                            });
                        });

                        ui.add_space(4.0);
                        centered_row(ui, 18.0, |ui| {
                            let preview_col = if summary.has_content {
                                pal.text_secondary
                            } else {
                                pal.text_muted
                            };
                            ui.label(
                                RichText::new(format!("Isi saat ini: {}", summary.preview))
                                    .size(12.0)
                                    .color(preview_col),
                            );
                            if summary.has_content && summary.size_bytes > 0 {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(clipboard::format_byte_size(summary.size_bytes))
                                            .font(FontId::monospace(11.0))
                                            .color(pal.text_muted),
                                    );
                                });
                            }
                        });
                    });

                if idx + 1 < snapshot.slots.len() {
                    ui.add_space(8.0);
                }
            }

            if let Some((sc, preview, plain, has_c)) = action_edit {
                self.open_edit_slot_editor(&sc, &preview, &plain, has_c);
            }
            if let Some(id) = action_clear {
                self.send_cmd(IpcCommand::ClearSlot(id));
            }
            if let Some(id) = action_delete {
                self.draft_config.slots.retain(|s| s.id != id);
                self.commit_config();
            }

            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "Mendukung teks biasa, teks berformat (Word/HTML/Excel), gambar, dan file. Ctrl+C dan Ctrl+V standar tetap berjalan normal.",
                )
                .size(11.5)
                .color(pal.text_muted),
            );
        });
    }

    fn render_behavior_tab(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        let mut cfg_changed = false;

        card(ui, pal, |ui| {
            ui.label(
                RichText::new("Perilaku Clipboard")
                    .size(14.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(8.0);

            if toggle_row_with_info(
                ui,
                pal,
                &mut self.draft_config.paste_plain_text_only,
                "Tempel sebagai teks biasa secara global (abaikan format & warna)",
                "Jika aktif, seluruh slot yang memakai mode 'Ikuti Global' hanya akan menempel teks polos tanpa format Word/HTML.",
            ) {
                cfg_changed = true;
            }
            ui.add_space(4.0);
            if toggle_row_with_info(
                ui,
                pal,
                &mut self.draft_config.persist_slot_contents,
                "Simpan isi teks slot ke file config saat aplikasi ditutup",
                "Menjaga isi teks setiap slot tetap ada setelah restart Windows. Demi privasi, format biner/gambar hanya disimpan di RAM.",
            ) {
                cfg_changed = true;
            }

            ui.add_space(8.0);
            centered_row(ui, 26.0, |ui| {
                ui.label(
                    RichText::new("Delay restore clipboard setelah Paste:")
                        .size(12.5)
                        .color(pal.text_secondary),
                );
                info_icon(
                    ui,
                    pal,
                    "Waktu tunggu sebelum Kosha mengembalikan isi clipboard asli Anda agar aplikasi target sempat membaca data Paste.",
                );
                let mut delay = self.draft_config.paste_restore_delay_ms as i32;
                if ui
                    .add(
                        egui::DragValue::new(&mut delay)
                            .range(30..=1000)
                            .speed(5)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    self.draft_config.paste_restore_delay_ms = delay.clamp(30, 1000) as u32;
                    cfg_changed = true;
                }
                ui.label(
                    RichText::new("Bawaan 120 ms — makin kecil makin responsif")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });

            ui.add_space(6.0);
            centered_row(ui, 26.0, |ui| {
                ui.label(
                    RichText::new("Batas memori maksimal per slot:")
                        .size(12.5)
                        .color(pal.text_secondary),
                );
                info_icon(
                    ui,
                    pal,
                    "Membatasi konsumsi RAM saat menyalin gambar/objek besar. Isi 0 untuk tanpa batas.",
                );
                let mut mem_mb = self.draft_config.max_slot_memory_mb as i32;
                if ui
                    .add(
                        egui::DragValue::new(&mut mem_mb)
                            .range(0..=256)
                            .speed(1)
                            .suffix(" MB"),
                    )
                    .changed()
                {
                    self.draft_config.max_slot_memory_mb = mem_mb.clamp(0, 256) as u32;
                    cfg_changed = true;
                }
                ui.label(
                    RichText::new("0 = tanpa batas, bawaan 32 MB")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                RichText::new("Indikator Ringan (Tanpa Popup)")
                    .size(12.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);
            if toggle_row(
                ui,
                pal,
                &mut self.draft_config.tray_flash_feedback,
                "Kedipan singkat ikon System Tray saat Copy/Paste berhasil (~350 ms, 0% GPU)",
            ) {
                cfg_changed = true;
            }
            ui.add_space(4.0);
            if toggle_row(
                ui,
                pal,
                &mut self.draft_config.audio_feedback,
                "Suara beep singkat opsional saat Copy/Paste berhasil",
            ) {
                cfg_changed = true;
            }
        });

        ui.add_space(12.0);

        card(ui, pal, |ui| {
            centered_row(ui, 26.0, |ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_lucide_icon(ui.painter(), ir, LucideIcon::ShieldCheck, pal.primary);
                ui.label(
                    RichText::new("Privasi & Keamanan")
                        .size(14.5)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (pbg, pfg, plbl) = if self.draft_config.auto_clear_minutes > 0 {
                        (
                            pal.primary_soft,
                            pal.primary,
                            format!("Auto-Clear: {} mnt", self.draft_config.auto_clear_minutes),
                        )
                    } else {
                        (
                            pal.surface_muted,
                            pal.text_muted,
                            "Auto-Clear: Nonaktif".to_string(),
                        )
                    };
                    badge(ui, &plbl, pbg, pfg);
                });
            });
            ui.add_space(8.0);

            centered_row(ui, 26.0, |ui| {
                ui.label(
                    RichText::new("Auto-Clear isi semua slot setelah idle:")
                        .size(12.5)
                        .color(pal.text_secondary),
                );
                info_icon(
                    ui,
                    pal,
                    "Mengosongkan seluruh slot otomatis bila tidak ada aktivitas Copy/Paste selama durasi ini.",
                );
                let mut mins = self.draft_config.auto_clear_minutes as i32;
                if ui
                    .add(
                        egui::DragValue::new(&mut mins)
                            .range(0..=1440)
                            .speed(1)
                            .suffix(" mnt"),
                    )
                    .changed()
                {
                    self.draft_config.auto_clear_minutes = mins.clamp(0, 1440) as u32;
                    cfg_changed = true;
                }
                ui.label(
                    RichText::new("0 = nonaktif, contoh: 15 atau 30 menit")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new("Aplikasi dikecualikan dari Special Copy (pisahkan koma):")
                    .size(12.5)
                    .color(pal.text_secondary),
            );
            ui.add_space(4.0);
            let avail_w = ui.available_width();
            let mut apply_excluded = false;
            centered_row(ui, BTN_HEIGHT, |ui| {
                let edit_w = (avail_w - 102.0).max(160.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.excluded_apps_text)
                        .desired_width(edit_w)
                        .hint_text("keepass, keepassxc, bitwarden, 1password"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply_excluded = true;
                }
                if secondary_button(ui, pal, "Terapkan", 88.0).clicked() {
                    apply_excluded = true;
                }
            });
            if apply_excluded {
                self.draft_config.excluded_apps =
                    AppConfig::parse_excluded_apps_csv(&self.excluded_apps_text);
                self.excluded_apps_text = self.draft_config.format_excluded_apps_csv();
                cfg_changed = true;
                self.ui_feedback = Some((
                    true,
                    format!(
                        "Daftar pengecualian diperbarui ({} aplikasi)",
                        self.draft_config.excluded_apps.len()
                    ),
                ));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Saat salah satu aplikasi di atas aktif (misalnya pengelola password), Special Copy akan dilewati otomatis demi keamanan.",
                )
                .size(11.5)
                .color(pal.text_muted),
            );
        });

        ui.add_space(12.0);

        card(ui, pal, |ui| {
            centered_row(ui, 26.0, |ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_lucide_icon(ui.painter(), ir, LucideIcon::Terminal, pal.primary);
                ui.label(
                    RichText::new("Kompatibilitas Aplikasi (Terminal / RDP)")
                        .size(14.5)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cbg, cfg_col, clbl) = if self.draft_config.compat_mode_enabled {
                        (pal.success_bg, pal.success_fg, "Shift+Insert Aktif")
                    } else {
                        (pal.surface_muted, pal.text_muted, "Nonaktif")
                    };
                    badge(ui, clbl, cbg, cfg_col);
                });
            });
            ui.add_space(8.0);

            if toggle_row_with_info(
                ui,
                pal,
                &mut self.draft_config.compat_mode_enabled,
                "Gunakan Shift+Insert & delay adaptif saat Paste di Terminal / RDP",
                "Aplikasi terminal klasik & Remote Desktop sering menolak Ctrl+V standar, sehingga Shift+Insert lebih andal.",
            ) {
                cfg_changed = true;
            }

            ui.add_space(6.0);
            centered_row(ui, 26.0, |ui| {
                ui.label(
                    RichText::new("Tambahan delay restore di aplikasi kompatibilitas:")
                        .size(12.5)
                        .color(pal.text_secondary),
                );
                let mut extra_ms = self.draft_config.compat_extra_restore_delay_ms as i32;
                if ui
                    .add(
                        egui::DragValue::new(&mut extra_ms)
                            .range(0..=1000)
                            .speed(10)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    self.draft_config.compat_extra_restore_delay_ms =
                        extra_ms.clamp(0, 1000) as u32;
                    cfg_changed = true;
                }
                ui.label(
                    RichText::new("Bawaan +180 ms")
                        .size(11.5)
                        .color(pal.text_muted),
                );
            });

            ui.add_space(8.0);
            ui.label(
                RichText::new("Daftar aplikasi Terminal / RDP (pisahkan koma):")
                    .size(12.5)
                    .color(pal.text_secondary),
            );
            ui.add_space(4.0);
            let compat_avail_w = ui.available_width();
            let mut apply_compat = false;
            centered_row(ui, BTN_HEIGHT, |ui| {
                let edit_w = (compat_avail_w - 102.0).max(160.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.compat_apps_text)
                        .desired_width(edit_w)
                        .hint_text("windowsterminal, cmd, powershell, pwsh, mstsc"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply_compat = true;
                }
                if secondary_button(ui, pal, "Terapkan", 88.0).clicked() {
                    apply_compat = true;
                }
            });
            if apply_compat {
                self.draft_config.compat_shift_insert_apps =
                    AppConfig::parse_excluded_apps_csv(&self.compat_apps_text);
                self.compat_apps_text = self.draft_config.format_compat_apps_csv();
                cfg_changed = true;
                self.ui_feedback = Some((
                    true,
                    format!(
                        "Daftar aplikasi kompatibilitas diperbarui ({} aplikasi)",
                        self.draft_config.compat_shift_insert_apps.len()
                    ),
                ));
            }
        });

        if cfg_changed {
            self.commit_config();
        }
    }

    fn render_program_tab(&mut self, ui: &mut egui::Ui, pal: &Palette, snapshot: &SharedState) {
        let mut cfg_changed = false;

        card(ui, pal, |ui| {
            centered_row(ui, 26.0, |ui| {
                ui.label(
                    RichText::new("Autostart, Tombol Tutup & Mode Portable")
                        .size(14.5)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (bg, fg) = if snapshot.autostart_status.is_enabled() {
                        (pal.success_bg, pal.success_fg)
                    } else {
                        (pal.surface_muted, pal.text_muted)
                    };
                    badge(ui, snapshot.autostart_status.label(), bg, fg);

                    let (mbg, mfg, mlbl) = if snapshot.is_portable {
                        (pal.success_bg, pal.success_fg, "Mode Portable")
                    } else {
                        (pal.surface_muted, pal.text_secondary, "Mode AppData")
                    };
                    badge(ui, mlbl, mbg, mfg);
                });
            });
            ui.add_space(8.0);

            if toggle_row(
                ui,
                pal,
                &mut self.draft_config.auto_start,
                "Auto-Start otomatis saat Windows menyala",
            ) {
                cfg_changed = true;
            }
            ui.add_space(4.0);
            if toggle_row_with_info(
                ui,
                pal,
                &mut self.draft_config.start_minimized,
                "Mulai tersembunyi di System Tray saat startup (--minimized)",
                "Saat komputer dinyalakan, Kosha langsung siaga di System Tray tanpa membuka jendela dashboard.",
            ) {
                cfg_changed = true;
            }

            ui.add_space(8.0);
            centered_row(ui, SEG_HEIGHT + 4.0, |ui| {
                ui.label(
                    RichText::new("Perilaku tombol tutup (X):")
                        .size(12.5)
                        .color(pal.text_secondary),
                );
                Frame::new()
                    .fill(pal.surface_muted)
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for action in CloseAction::all() {
                                if segmented_button(
                                    ui,
                                    pal,
                                    action.label(),
                                    self.draft_config.close_action == action,
                                    SEG_HEIGHT - 4.0,
                                )
                                .clicked()
                                {
                                    self.draft_config.close_action = action;
                                    self.draft_config.minimize_to_tray_on_close =
                                        !matches!(action, CloseAction::ExitApp);
                                    cfg_changed = true;
                                }
                            }
                        });
                    });
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            centered_row(ui, BTN_HEIGHT, |ui| {
                let priv_label = if snapshot.is_elevated {
                    "Hak Akses: Administrator"
                } else {
                    "Hak Akses: User Standar"
                };
                let (pbg, pfg) = if snapshot.is_elevated {
                    (pal.success_bg, pal.success_fg)
                } else {
                    (pal.surface_muted, pal.text_secondary)
                };
                badge(ui, priv_label, pbg, pfg);

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cfg_dir = std::path::Path::new(&snapshot.config_path)
                        .parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(AppConfig::config_dir);
                    if secondary_icon_button(
                        ui,
                        pal,
                        LucideIcon::FolderOpen,
                        "Buka Folder Config",
                        152.0,
                    )
                    .clicked()
                    {
                        let _ = win_util::open_folder(&cfg_dir);
                    }
                    if !snapshot.is_elevated
                        && secondary_button(ui, pal, "Restart Admin", 110.0).clicked()
                    {
                        self.restarting_admin = true;
                        let _ = self.ipc.send_command(IpcCommand::ShutdownDaemon);
                        std::thread::sleep(Duration::from_millis(200));
                        match win_util::restart_as_admin(&[]) {
                            Ok(()) => std::process::exit(0),
                            Err(e) => {
                                self.restarting_admin = false;
                                self.ui_feedback = Some((false, e));
                            }
                        }
                    }
                });
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new(format!("Lokasi Config: {}", snapshot.config_path))
                    .font(FontId::monospace(11.5))
                    .color(pal.text_muted),
            );

            ui.add_space(8.0);
            centered_row(ui, BTN_HEIGHT, |ui| {
                if secondary_icon_button(
                    ui,
                    pal,
                    LucideIcon::Upload,
                    "Ekspor Config (.json)",
                    162.0,
                )
                .clicked()
                {
                    if let Some(path) = win_util::pick_save_json_path(app_info::CONFIG_FILENAME) {
                        match self.draft_config.save_to(&path) {
                            Ok(()) => {
                                self.ui_feedback = Some((
                                    true,
                                    format!("Konfigurasi berhasil diekspor ke {}", path.display()),
                                ));
                            }
                            Err(e) => {
                                self.ui_feedback = Some((false, e));
                            }
                        }
                    }
                }
                if secondary_icon_button(
                    ui,
                    pal,
                    LucideIcon::Download,
                    "Impor Config (.json)",
                    162.0,
                )
                .clicked()
                {
                    if let Some(path) = win_util::pick_open_json_path() {
                        match AppConfig::import_from(&path) {
                            Ok(imported) => {
                                self.draft_config = imported;
                                self.excluded_apps_text =
                                    self.draft_config.format_excluded_apps_csv();
                                self.compat_apps_text =
                                    self.draft_config.format_compat_apps_csv();
                                cfg_changed = true;
                                self.ui_feedback = Some((
                                    true,
                                    format!(
                                        "Konfigurasi berhasil diimpor dari {} ({} slot)",
                                        path.display(),
                                        self.draft_config.slots.len()
                                    ),
                                ));
                            }
                            Err(e) => {
                                self.ui_feedback = Some((false, e));
                            }
                        }
                    }
                }
                let portable_btn_lbl = if snapshot.is_portable {
                    "Pindah ke AppData"
                } else {
                    "Aktifkan Mode Portable"
                };
                if secondary_button(ui, pal, portable_btn_lbl, 162.0).clicked() {
                    let target_enable = !snapshot.is_portable;
                    self.send_cmd(IpcCommand::SetPortableMode(target_enable));
                    self.ui_feedback = Some((
                        true,
                        if target_enable {
                            format!(
                                "Mengaktifkan Mode Portable ({} di folder aplikasi)",
                                app_info::CONFIG_FILENAME
                            )
                        } else {
                            format!(
                                "Memindahkan config ke %APPDATA%\\AndaruStudio\\Kosha\\{}",
                                app_info::CONFIG_FILENAME
                            )
                        },
                    ));
                }
            });
        });

        if cfg_changed {
            self.commit_config();
        }

        ui.add_space(12.0);

        card(ui, pal, |ui| {
            centered_row(ui, BTN_HEIGHT, |ui| {
                ui.label(
                    RichText::new("Log Aktivitas Terbaru")
                        .size(14.0)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, pal, "Bersihkan Log", 110.0).clicked() {
                        if let Ok(mut st) = self.shared_state.lock() {
                            st.logs.clear();
                        }
                        self.send_cmd(IpcCommand::ClearLogs);
                    }
                });
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if snapshot.logs.is_empty() {
                        ui.label(
                            RichText::new("(Belum ada log aktivitas)")
                                .size(11.5)
                                .color(pal.text_muted),
                        );
                    } else {
                        for entry in &snapshot.logs {
                            let color = match entry.level.as_str() {
                                "WARN" => pal.warn_fg,
                                "ERR" => pal.danger_fg,
                                _ => pal.text_secondary,
                            };
                            ui.label(
                                RichText::new(format!(
                                    "[{}] [{}] {}",
                                    entry.timestamp, entry.level, entry.message
                                ))
                                .font(FontId::monospace(11.5))
                                .color(color),
                            );
                        }
                    }
                });
        });
    }

    fn render_about_tab(&mut self, ui: &mut egui::Ui, pal: &Palette, snapshot: &SharedState) {
        card(ui, pal, |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = &self.app_icon_texture {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(64.0, 64.0)));
                    ui.add_space(12.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(app_info::BRAND_NAME)
                            .size(20.0)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.label(
                        RichText::new(app_info::SUBTITLE)
                            .size(13.5)
                            .strong()
                            .color(pal.text_secondary),
                    );
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("By {}", app_info::AUTHOR))
                                .size(12.5)
                                .strong()
                                .color(pal.primary),
                        );
                        badge(
                            ui,
                            &format!("v{}", app_info::VERSION),
                            pal.primary_soft,
                            pal.primary,
                        );
                    });
                });
            });

            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                if link_with_icon(ui, pal, app_info::WEBSITE_URL).clicked() {
                    let _ = win_util::open_url(app_info::WEBSITE_URL);
                }
                ui.add_space(6.0);
                if primary_icon_button(
                    ui,
                    pal,
                    LucideIcon::ExternalLink,
                    "Kunjungi Website AndaruStudio",
                    236.0,
                )
                .clicked()
                {
                    let _ = win_util::open_url(app_info::WEBSITE_URL);
                }
            });

            ui.add_space(14.0);
            ui.label(
                RichText::new(
                    "Utilitas produktivitas Windows ringan berbasis Rust untuk menyimpan dan menempel berbagai isi clipboard (teks, teks berformat, gambar, dan file) melalui shortcut khusus yang dapat diatur sendiri tanpa mengganggu Ctrl+C dan Ctrl+V standar.",
                )
                .size(12.5)
                .color(pal.text_secondary),
            );

            ui.add_space(10.0);
            let about_inner_w = ui.available_width();
            Frame::new()
                .fill(pal.surface_muted)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width((about_inner_w - 24.0).max(200.0));
                    ui.label(
                        RichText::new("Filosofi Nama \"Kosha\"")
                            .size(12.5)
                            .strong()
                            .color(pal.primary),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new(
                            "Nama Kosha berasal dari bahasa Sanskerta yang berarti perbendaharaan, wadah simpanan, atau brankas yang tertata rapi. Sesuai maknanya, aplikasi ini menjaga seluruh salinan penting Anda tetap aman dan siap dipanggil seketika lewat shortcut pilihan Anda.",
                        )
                        .size(12.0)
                        .color(pal.text_secondary),
                    );
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if let Some(logo) = &self.studio_logo_texture {
                    ui.add(egui::Image::new(logo).fit_to_exact_size(Vec2::new(36.0, 36.0)));
                    ui.add_space(8.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{} — By {}", app_info::APP_NAME, app_info::AUTHOR))
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Versi {} • Engine: Native Rust Win32 • Renderer: {} • Lisensi: Apache-2.0",
                            app_info::VERSION,
                            self.renderer_info
                        ))
                        .size(11.5)
                        .color(pal.text_secondary),
                    );
                });
            });
            ui.add_space(4.0);
            let mode_text = if snapshot.is_portable {
                "Portable"
            } else {
                "AppData Fallback"
            };
            ui.label(
                RichText::new(format!(
                    "Lokasi Konfigurasi: {} ({})",
                    snapshot.config_path, mode_text
                ))
                .font(FontId::monospace(11.5))
                .color(pal.text_muted),
            );
        });
    }

    fn render_slot_editor_modal(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(mut ed) = self.editor.take() else {
            return;
        };

        if let Some(target) = ed.recording {
            if let Some(captured) = capture_hotkey_from_egui(ctx) {
                if captured.is_reserved_normal_copy_paste() {
                    ed.error_msg = Some(
                        "Ctrl+C, Ctrl+V, dan Ctrl+X biasa dilindungi agar copy-paste standar tetap aman."
                            .to_string(),
                    );
                } else {
                    ed.error_msg = None;
                    match target {
                        RecordTarget::Copy => ed.copy_hotkey = captured,
                        RecordTarget::Paste => ed.paste_hotkey = captured,
                    }
                    ed.recording = None;
                }
            }
        }

        let mut close_without_save = false;
        let mut save_clicked = false;
        let mut open = true;
        let title = if ed.is_new {
            "Tambah Slot Baru".to_string()
        } else {
            format!("Edit Slot: {}", ed.name)
        };

        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(540.0, 505.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Nama Slot")
                        .size(12.5)
                        .strong()
                        .color(pal.text_primary),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut ed.name)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);

                ui.columns(2, |cols| {
                    // Copy Hotkey Recorder
                    cols[0].label(
                        RichText::new("Shortcut Copy Special")
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    let copy_rec = ed.recording == Some(RecordTarget::Copy);
                    cols[0].horizontal(|ui| {
                        let txt = if copy_rec {
                            "Tekan kombinasi tombol...".to_string()
                        } else {
                            ed.copy_hotkey.format_display()
                        };
                        let bg = if copy_rec {
                            pal.primary_soft
                        } else {
                            pal.surface_muted
                        };
                        Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if copy_rec { pal.primary } else { pal.border },
                            ))
                            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(130.0);
                                ui.label(RichText::new(txt).size(12.0).strong().color(pal.text_primary));
                            });
                        let rec_lbl = if copy_rec { "Batal" } else { "Rekam" };
                        if secondary_button(ui, pal, rec_lbl, 58.0).clicked() {
                            ed.recording = if copy_rec {
                                None
                            } else {
                                Some(RecordTarget::Copy)
                            };
                        }
                        if secondary_button(ui, pal, "x", 28.0).clicked() {
                            ed.copy_hotkey = HotkeyBinding::default();
                            ed.recording = None;
                        }
                    });

                    // Paste Hotkey Recorder
                    cols[1].label(
                        RichText::new("Shortcut Paste Special")
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    let paste_rec = ed.recording == Some(RecordTarget::Paste);
                    cols[1].horizontal(|ui| {
                        let txt = if paste_rec {
                            "Tekan kombinasi tombol...".to_string()
                        } else {
                            ed.paste_hotkey.format_display()
                        };
                        let bg = if paste_rec {
                            pal.primary_soft
                        } else {
                            pal.surface_muted
                        };
                        Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if paste_rec { pal.primary } else { pal.border },
                            ))
                            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_min_width(130.0);
                                ui.label(RichText::new(txt).size(12.0).strong().color(pal.text_primary));
                            });
                        let rec_lbl = if paste_rec { "Batal" } else { "Rekam" };
                        if secondary_button(ui, pal, rec_lbl, 58.0).clicked() {
                            ed.recording = if paste_rec {
                                None
                            } else {
                                Some(RecordTarget::Paste)
                            };
                        }
                        if secondary_button(ui, pal, "x", 28.0).clicked() {
                            ed.paste_hotkey = HotkeyBinding::default();
                            ed.recording = None;
                        }
                    });
                });

                ui.add_space(4.0);
                ui.label(
                    RichText::new("Klik Rekam lalu tekan kombinasi tombol (misal Ctrl + Shift + C atau F8). Ctrl+C/V/X standar dilindungi.")
                        .size(11.0)
                        .color(pal.text_muted),
                );
                ui.add_space(8.0);

                centered_row(ui, SEG_HEIGHT + 4.0, |ui| {
                    ui.label(
                        RichText::new("Mode Paste Slot:")
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    Frame::new()
                        .fill(pal.surface_muted)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for mode in SlotPasteMode::all() {
                                    if segmented_button(
                                        ui,
                                        pal,
                                        mode.label(),
                                        ed.paste_mode == mode,
                                        SEG_HEIGHT - 4.0,
                                    )
                                    .clicked()
                                    {
                                        ed.paste_mode = mode;
                                    }
                                }
                            });
                        });
                });
                ui.add_space(6.0);

                centered_row(ui, SEG_HEIGHT + 4.0, |ui| {
                    ui.label(
                        RichText::new("Transformasi Teks:")
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    Frame::new()
                        .fill(pal.surface_muted)
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for tf in SlotTextTransform::all() {
                                    if segmented_button(
                                        ui,
                                        pal,
                                        tf.label(),
                                        ed.text_transform == tf,
                                        SEG_HEIGHT - 4.0,
                                    )
                                    .clicked()
                                    {
                                        ed.text_transform = tf;
                                    }
                                }
                            });
                        });
                });
                ui.add_space(8.0);

                centered_row(ui, 24.0, |ui| {
                    let lbl = if ed.has_non_text_content && !ed.text_dirty {
                        format!("Isi Slot Saat Ini: {}", ed.initial_preview)
                    } else {
                        "Isi Teks Slot (opsional)".to_string()
                    };
                    ui.label(
                        RichText::new(lbl)
                            .size(12.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_link_button(ui, pal, "Kosongkan", false).clicked() {
                            ed.text_content.clear();
                            ed.cleared = true;
                            ed.text_dirty = true;
                        }
                        ui.add_enabled_ui(!ed.text_content.is_empty(), |ui| {
                            for (lbl_btn, tf_btn) in [
                                ("lower", SlotTextTransform::Lowercase),
                                ("UPPER", SlotTextTransform::Uppercase),
                                ("1 Baris", SlotTextTransform::SingleLine),
                                ("Trim", SlotTextTransform::TrimWhitespace),
                            ] {
                                if ghost_link_button(ui, pal, lbl_btn, false).clicked() {
                                    ed.text_content = tf_btn.apply(&ed.text_content);
                                    ed.text_dirty = true;
                                    ed.cleared = false;
                                }
                            }
                        });
                    });
                });

                egui::ScrollArea::vertical()
                    .max_height(130.0)
                    .show(ui, |ui| {
                        if ui
                            .add_sized(
                                [ui.available_width(), 120.0],
                                egui::TextEdit::multiline(&mut ed.text_content),
                            )
                            .changed()
                        {
                            ed.text_dirty = true;
                            ed.cleared = false;
                        }
                    });

                if let Some(err) = &ed.error_msg {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.0).strong().color(pal.danger_fg));
                }

                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary_button(ui, pal, "Simpan Slot", 104.0).clicked() {
                        save_clicked = true;
                    }
                    if secondary_button(ui, pal, "Batal", 78.0).clicked() {
                        close_without_save = true;
                    }
                });
            });

        if !open || close_without_save {
            self.close_editor();
            return;
        }

        if save_clicked {
            match self.validate_editor(&ed) {
                Ok(()) => {
                    let new_slot = SlotConfig {
                        id: ed.slot_id.clone(),
                        name: ed.name.trim().to_string(),
                        copy_hotkey: ed.copy_hotkey.clone(),
                        paste_hotkey: ed.paste_hotkey.clone(),
                        paste_mode: ed.paste_mode,
                        text_transform: ed.text_transform,
                        saved_text: None,
                    };
                    if let Some(existing) = self
                        .draft_config
                        .slots
                        .iter_mut()
                        .find(|s| s.id == ed.slot_id)
                    {
                        *existing = new_slot;
                    } else {
                        self.draft_config.slots.push(new_slot);
                    }
                    self.commit_config();

                    if ed.cleared {
                        self.send_cmd(IpcCommand::ClearSlot(ed.slot_id.clone()));
                    } else if ed.text_dirty {
                        self.send_cmd(IpcCommand::SetSlotPlainText {
                            slot_id: ed.slot_id.clone(),
                            text: ed.text_content.clone(),
                        });
                    }
                    self.close_editor();
                    return;
                }
                Err(msg) => {
                    ed.error_msg = Some(msg);
                }
            }
        }

        self.editor = Some(ed);
    }

    fn validate_editor(&self, ed: &SlotEditorState) -> Result<(), String> {
        if ed.name.trim().is_empty() {
            return Err("Nama slot tidak boleh kosong.".to_string());
        }
        if !ed.copy_hotkey.is_valid() {
            return Err("Shortcut Copy Special belum diatur atau tidak valid.".to_string());
        }
        if !ed.paste_hotkey.is_valid() {
            return Err("Shortcut Paste Special belum diatur atau tidak valid.".to_string());
        }
        if ed.copy_hotkey.is_reserved_normal_copy_paste()
            || ed.paste_hotkey.is_reserved_normal_copy_paste()
        {
            return Err("Ctrl+C, Ctrl+V, dan Ctrl+X standar tidak dapat digunakan.".to_string());
        }
        if ed.copy_hotkey.equals_binding(&ed.paste_hotkey) {
            return Err("Shortcut Copy dan Paste dalam satu slot tidak boleh sama.".to_string());
        }
        for other in &self.draft_config.slots {
            if other.id == ed.slot_id {
                continue;
            }
            if ed.copy_hotkey.equals_binding(&other.copy_hotkey)
                || ed.copy_hotkey.equals_binding(&other.paste_hotkey)
            {
                return Err(format!(
                    "Shortcut Copy '{}' sudah dipakai oleh slot '{}'.",
                    ed.copy_hotkey.format_display(),
                    other.name
                ));
            }
            if ed.paste_hotkey.equals_binding(&other.copy_hotkey)
                || ed.paste_hotkey.equals_binding(&other.paste_hotkey)
            {
                return Err(format!(
                    "Shortcut Paste '{}' sudah dipakai oleh slot '{}'.",
                    ed.paste_hotkey.format_display(),
                    other.name
                ));
            }
        }
        Ok(())
    }
}

fn capture_hotkey_from_egui(ctx: &egui::Context) -> Option<HotkeyBinding> {
    let win_down = unsafe {
        ((GetAsyncKeyState(VK_LWIN as i32) & (0x8000u16 as i16)) != 0)
            || ((GetAsyncKeyState(VK_RWIN as i32) & (0x8000u16 as i16)) != 0)
    };

    ctx.input(|i| {
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            {
                if let Some(vk) = egui_key_to_vk(*key) {
                    let mut mods: u32 = 0;
                    if modifiers.ctrl {
                        mods |= MOD_CONTROL;
                    }
                    if modifiers.alt {
                        mods |= MOD_ALT;
                    }
                    if modifiers.shift {
                        mods |= MOD_SHIFT;
                    }
                    if win_down || modifiers.mac_cmd {
                        mods |= MOD_WIN;
                    }
                    let binding = HotkeyBinding::new(mods, vk);
                    if binding.is_valid() {
                        return Some(binding);
                    }
                }
            }
        }
        None
    })
}

fn egui_key_to_vk(key: egui::Key) -> Option<u32> {
    use egui::Key::*;
    let vk = match key {
        A => 0x41,
        B => 0x42,
        C => 0x43,
        D => 0x44,
        E => 0x45,
        F => 0x46,
        G => 0x47,
        H => 0x48,
        I => 0x49,
        J => 0x4A,
        K => 0x4B,
        L => 0x4C,
        M => 0x4D,
        N => 0x4E,
        O => 0x4F,
        P => 0x50,
        Q => 0x51,
        R => 0x52,
        S => 0x53,
        T => 0x54,
        U => 0x55,
        V => 0x56,
        W => 0x57,
        X => 0x58,
        Y => 0x59,
        Z => 0x5A,
        Num0 => 0x30,
        Num1 => 0x31,
        Num2 => 0x32,
        Num3 => 0x33,
        Num4 => 0x34,
        Num5 => 0x35,
        Num6 => 0x36,
        Num7 => 0x37,
        Num8 => 0x38,
        Num9 => 0x39,
        F1 => 0x70,
        F2 => 0x71,
        F3 => 0x72,
        F4 => 0x73,
        F5 => 0x74,
        F6 => 0x75,
        F7 => 0x76,
        F8 => 0x77,
        F9 => 0x78,
        F10 => 0x79,
        F11 => 0x7A,
        F12 => 0x7B,
        F13 => 0x7C,
        F14 => 0x7D,
        F15 => 0x7E,
        F16 => 0x7F,
        F17 => 0x80,
        F18 => 0x81,
        F19 => 0x82,
        F20 => 0x83,
        Space => 0x20,
        Enter => 0x0D,
        Backspace => 0x08,
        Delete => 0x2E,
        Insert => 0x2D,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Minus => 0xBD,
        Equals => 0xBB,
        OpenBracket => 0xDB,
        CloseBracket => 0xDD,
        Backslash => 0xDC,
        Semicolon => 0xBA,
        Quote => 0xDE,
        Comma => 0xBC,
        Period => 0xBE,
        Slash => 0xBF,
        Backtick => 0xC0,
        _ => return None,
    };
    Some(vk)
}

fn centered_row(ui: &mut egui::Ui, height: f32, add_contents: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), height),
        Layout::left_to_right(Align::Center),
        add_contents,
    );
}

fn card(ui: &mut egui::Ui, pal: &Palette, add_contents: impl FnOnce(&mut egui::Ui)) {
    Frame::new()
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

fn primary_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    min_width: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).strong().color(Color32::WHITE))
            .fill(pal.primary)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(Vec2::new(min_width, BTN_HEIGHT)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn secondary_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    min_width: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(pal.text_primary))
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(Vec2::new(min_width, BTN_HEIGHT)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn danger_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    min_width: f32,
) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(pal.danger_fg))
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.danger_bg))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(Vec2::new(min_width, BTN_HEIGHT)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn ghost_link_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    underline: bool,
) -> egui::Response {
    let mut rt = RichText::new(label).size(12.0).strong().color(pal.primary);
    if underline {
        rt = rt.underline();
    }
    ui.add(
        egui::Button::new(rt)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn segmented_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    selected: bool,
    height: f32,
) -> egui::Response {
    let fill = if selected {
        pal.surface
    } else {
        Color32::TRANSPARENT
    };
    let text_col = if selected {
        pal.primary
    } else {
        pal.text_secondary
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, pal.border)
    } else {
        Stroke::NONE
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).strong().color(text_col))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(Vec2::new(0.0, height)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pill_toggle(ui: &mut egui::Ui, pal: &Palette, on: &mut bool) -> egui::Response {
    let desired = Vec2::new(42.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let track_col = if *on { pal.success_solid } else { pal.toggle_off };
    let radius = rect.height() * 0.5;
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius.round() as u8), track_col);
    let knob_r = radius - 3.0;
    let x_min = rect.left() + radius;
    let x_max = rect.right() - radius;
    let knob_x = x_min + (x_max - x_min) * t;
    painter.circle_filled(Pos2::new(knob_x, rect.center().y), knob_r, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn toggle_row(ui: &mut egui::Ui, pal: &Palette, on: &mut bool, label: &str) -> bool {
    let mut changed = false;
    centered_row(ui, 26.0, |ui| {
        if pill_toggle(ui, pal, on).changed() {
            changed = true;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(label).size(12.5).color(pal.text_primary));
    });
    changed
}

fn info_icon(ui: &mut egui::Ui, pal: &Palette, tooltip: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
    let bg = if resp.hovered() {
        pal.primary_soft
    } else {
        pal.surface_muted
    };
    let fg = if resp.hovered() {
        pal.primary
    } else {
        pal.text_secondary
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 7.5, bg);
    painter.circle_stroke(rect.center(), 7.5, Stroke::new(1.0_f32, pal.border));
    painter.text(
        Pos2::new(rect.center().x, rect.center().y + 0.3),
        egui::Align2::CENTER_CENTER,
        "i",
        FontId::proportional(10.5),
        fg,
    );
    resp.on_hover_text(tooltip);
}

fn toggle_row_with_info(
    ui: &mut egui::Ui,
    pal: &Palette,
    on: &mut bool,
    label: &str,
    tooltip: &str,
) -> bool {
    let mut changed = false;
    centered_row(ui, 26.0, |ui| {
        if pill_toggle(ui, pal, on).changed() {
            changed = true;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(label).size(12.5).color(pal.text_primary));
        info_icon(ui, pal, tooltip);
    });
    changed
}

fn render_keycap_combo(
    ui: &mut egui::Ui,
    pal: &Palette,
    prefix: &str,
    combo: &str,
    prefix_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(format!("{prefix}:")).size(11.0).strong().color(prefix_color));
        let keys: Vec<&str> = combo
            .split('+')
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .collect();
        if keys.is_empty() || combo.eq_ignore_ascii_case("Tidak ada") {
            ui.label(RichText::new("Tidak ada").size(11.0).color(pal.text_muted));
            return;
        }
        for key in keys {
            Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(key)
                            .font(FontId::monospace(10.5))
                            .strong()
                            .color(pal.text_primary),
                    );
                });
        }
    });
}

fn render_modal_backdrop(ctx: &egui::Context, id_str: &str) {
    let rect = ctx.screen_rect();
    egui::Area::new(egui::Id::new(id_str))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let _ = ui.allocate_exact_size(rect.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(120));
        });
}

fn segmented_tab_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: LucideIcon,
    label: &str,
    selected: bool,
    height: f32,
) -> egui::Response {
    let text_col = if selected {
        pal.primary
    } else {
        pal.text_secondary
    };
    let galley = egui::WidgetText::from(RichText::new(label).size(12.0).strong().color(text_col))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
    let icon_size = 13.5_f32;
    let gap = 6.0_f32;
    let content_w = icon_size + gap + galley.size().x;
    let width = content_w + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fill = if selected {
        pal.surface
    } else if resp.hovered() {
        pal.border.linear_multiply(0.35)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), fill);
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            Stroke::new(1.0_f32, pal.border),
            egui::StrokeKind::Inside,
        );
    }
    let start_x = rect.center().x - content_w * 0.5;
    paint_lucide_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(start_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        ),
        icon,
        text_col,
    );
    painter.galley(
        Pos2::new(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[allow(clippy::too_many_arguments)]
fn icon_button_internal(
    ui: &mut egui::Ui,
    icon: LucideIcon,
    label: &str,
    min_width: f32,
    fill: Color32,
    hover_fill: Color32,
    stroke_col: Option<Color32>,
    fg: Color32,
    strong: bool,
) -> egui::Response {
    let mut rt = RichText::new(label).size(12.0).color(fg);
    if strong {
        rt = rt.strong();
    }
    let galley = egui::WidgetText::from(rt).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let icon_size = 13.5_f32;
    let gap = 6.0_f32;
    let content_w = icon_size + gap + galley.size().x;
    let width = min_width.max(content_w + 20.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, BTN_HEIGHT), Sense::click());
    let bg = if resp.hovered() { hover_fill } else { fill };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), bg);
    if let Some(sc) = stroke_col {
        painter.rect_stroke(
            rect,
            CornerRadius::same(RADIUS_CONTROL),
            Stroke::new(1.0_f32, sc),
            egui::StrokeKind::Inside,
        );
    }
    let start_x = rect.center().x - content_w * 0.5;
    paint_lucide_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(start_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        ),
        icon,
        fg,
    );
    painter.galley(
        Pos2::new(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn primary_icon_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: LucideIcon,
    label: &str,
    min_width: f32,
) -> egui::Response {
    icon_button_internal(
        ui,
        icon,
        label,
        min_width,
        pal.primary,
        pal.primary.linear_multiply(0.88),
        None,
        Color32::WHITE,
        true,
    )
}

fn secondary_icon_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: LucideIcon,
    label: &str,
    min_width: f32,
) -> egui::Response {
    icon_button_internal(
        ui,
        icon,
        label,
        min_width,
        pal.surface,
        pal.surface_muted,
        Some(pal.border),
        pal.text_primary,
        false,
    )
}

fn danger_icon_button(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: LucideIcon,
    label: &str,
    min_width: f32,
) -> egui::Response {
    icon_button_internal(
        ui,
        icon,
        label,
        min_width,
        pal.surface,
        pal.danger_bg,
        Some(pal.danger_bg),
        pal.danger_fg,
        false,
    )
}

fn link_with_icon(ui: &mut egui::Ui, pal: &Palette, label: &str) -> egui::Response {
    let galley = egui::WidgetText::from(RichText::new(label).size(12.5).color(pal.primary))
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
    let icon_size = 13.5_f32;
    let gap = 5.0_f32;
    let content_w = icon_size + gap + galley.size().x;
    let width = content_w + 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::click());
    let color = if resp.hovered() {
        pal.primary.linear_multiply(0.82)
    } else {
        pal.primary
    };
    let start_x = rect.center().x - content_w * 0.5;
    let painter = ui.painter();
    paint_lucide_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(start_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        ),
        LucideIcon::Link2,
        color,
    );
    painter.galley(
        Pos2::new(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn theme_toggle_button(ui: &mut egui::Ui, pal: &Palette, dark_mode: bool) -> egui::Response {
    let label = if dark_mode { "Terang" } else { "Gelap" };
    let desired = Vec2::new(82.0, BTN_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let bg = if resp.hovered() {
        pal.primary_soft
    } else {
        pal.surface_muted
    };
    let stroke_col = if resp.hovered() {
        pal.primary
    } else {
        pal.border
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_CONTROL),
        Stroke::new(1.0_f32, stroke_col),
        egui::StrokeKind::Inside,
    );

    let icon = if dark_mode {
        LucideIcon::Sun
    } else {
        LucideIcon::Moon
    };
    let icon_col = if dark_mode {
        pal.warn_fg
    } else {
        pal.text_secondary
    };
    paint_lucide_icon(
        painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::splat(13.5),
        ),
        icon,
        icon_col,
    );
    painter.text(
        Pos2::new(rect.left() + 29.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.5),
        pal.text_primary,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn install_windows_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "segoe_ui".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}

fn load_texture_from_png(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(name, color_img, egui::TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autostart::AutostartStatus;
    use crate::engine::SlotRuntimeSummary;
    use egui::Rect;

    fn sample_state() -> SharedState {
        let cfg = AppConfig::default();
        let slots = cfg
            .slots
            .iter()
            .map(|s| SlotRuntimeSummary {
                id: s.id.clone(),
                name: s.name.clone(),
                copy_display: s.copy_hotkey.format_display(),
                paste_display: s.paste_hotkey.format_display(),
                paste_mode: s.paste_mode,
                text_transform: s.text_transform,
                preview: "(Kosong)".to_string(),
                has_content: false,
                format_count: 0,
                size_bytes: 0,
                plain_text: String::new(),
            })
            .collect();
        SharedState {
            config: cfg,
            paused: false,
            hotkeys_suspended: false,
            registration_errors: Vec::new(),
            slots,
            last_action_note: "Siap menerima shortcut.".to_string(),
            autostart_status: AutostartStatus::Disabled,
            is_elevated: false,
            is_portable: false,
            config_path: "config.json".to_string(),
            total_memory_bytes: 0,
            tray_config_version: 0,
            logs: Vec::new(),
        }
    }

    #[test]
    fn multi_frame_slots_layout_is_stable_without_oscillation() {
        let ctx = egui::Context::default();
        let pal = Palette::light();
        let snapshot = sample_state();
        let mut frame_rects: Vec<(Rect, Rect, Rect)> = Vec::new();

        for _ in 0..3 {
            let mut header_rect = Rect::NOTHING;
            let mut slots_rect = Rect::NOTHING;
            let mut footer_rect = Rect::NOTHING;

            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(860.0, 620.0))),
                ..Default::default()
            };

            let _ = ctx.run(raw_input, |ctx| {
                let hr = egui::TopBottomPanel::top("header_panel")
                    .frame(
                        Frame::new()
                            .fill(pal.surface)
                            .inner_margin(Margin::symmetric(18, 12))
                            .stroke(Stroke::new(1.0_f32, pal.border)),
                    )
                    .show(ctx, |ui| {
                        centered_row(ui, 36.0, |ui| {
                            ui.label(app_info::BRAND_NAME);
                            badge(ui, "Aktif • 2 Slot", pal.success_bg, pal.success_fg);
                        });
                    });
                header_rect = hr.response.rect;

                let fr = egui::TopBottomPanel::bottom("footer_panel")
                    .frame(
                        Frame::new()
                            .fill(pal.surface)
                            .inner_margin(Margin::symmetric(18, 8))
                            .stroke(Stroke::new(1.0_f32, pal.border)),
                    )
                    .show(ctx, |ui| {
                        centered_row(ui, 24.0, |ui| {
                            ui.label(app_info::APP_NAME);
                        });
                    });
                footer_rect = fr.response.rect;

                egui::CentralPanel::default()
                    .frame(Frame::new().fill(pal.bg_app).inner_margin(Margin::same(16)))
                    .show(ctx, |ui| {
                        let resp = Frame::new()
                            .fill(pal.surface)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(RADIUS_CARD))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let card_inner_w = ui.available_width();
                                for summary in &snapshot.slots {
                                    Frame::new()
                                        .fill(pal.surface_muted)
                                        .stroke(Stroke::new(1.0_f32, pal.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(14, 10))
                                        .show(ui, |ui| {
                                            ui.set_width((card_inner_w - 28.0).max(200.0));
                                            centered_row(ui, BTN_HEIGHT, |ui| {
                                                ui.label(&summary.name);
                                                badge(
                                                    ui,
                                                    &summary.copy_display,
                                                    pal.primary_soft,
                                                    pal.primary,
                                                );
                                            });
                                        });
                                }
                            });
                        slots_rect = resp.response.rect;
                    });
            });

            frame_rects.push((header_rect, slots_rect, footer_rect));
        }

        assert_eq!(frame_rects[1], frame_rects[2], "Layout oscillated across frames");
    }

    #[test]
    fn multi_frame_hover_sweep_has_zero_layout_oscillation() {
        let snapshot = sample_state();
        let hover_points = [
            Pos2::new(60.0, 26.0),   // header title
            Pos2::new(790.0, 26.0),  // theme toggle button
            Pos2::new(220.0, 72.0),  // tab bar
            Pos2::new(760.0, 145.0), // + Tambah Slot / Reset buttons
            Pos2::new(250.0, 210.0), // slot card 1
            Pos2::new(720.0, 210.0), // slot card 1 Edit button
            Pos2::new(250.0, 285.0), // slot card 2
            Pos2::new(720.0, 285.0), // slot card 2 Edit button
            Pos2::new(780.0, 600.0), // footer About link
            Pos2::new(430.0, 310.0), // center background
        ];

        for dark in [false, true] {
            let ctx = egui::Context::default();
            let pal = if dark { Palette::dark() } else { Palette::light() };
            let mut rects: Vec<(Rect, Rect, Rect)> = Vec::new();

            for pos in hover_points {
                let mut header_rect = Rect::NOTHING;
                let mut slots_rect = Rect::NOTHING;
                let mut footer_rect = Rect::NOTHING;

                let raw_input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(860.0, 620.0))),
                    events: vec![egui::Event::PointerMoved(pos)],
                    ..Default::default()
                };

                let _ = ctx.run(raw_input, |ctx| {
                    let hr = egui::TopBottomPanel::top("header_panel")
                        .frame(
                            Frame::new()
                                .fill(pal.surface)
                                .inner_margin(Margin::symmetric(18, 12))
                                .stroke(Stroke::new(1.0_f32, pal.border)),
                        )
                        .show(ctx, |ui| {
                            centered_row(ui, 36.0, |ui| {
                                ui.label(app_info::BRAND_NAME);
                                badge(ui, "Aktif • 2 Slot", pal.success_bg, pal.success_fg);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let _ = theme_toggle_button(ui, &pal, dark);
                                });
                            });
                            ui.add_space(10.0);
                            Frame::new()
                                .fill(pal.surface_muted)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let _ = segmented_tab_button(
                                            ui,
                                            &pal,
                                            LucideIcon::ClipboardList,
                                            "Slot Clipboard",
                                            true,
                                            SEG_HEIGHT,
                                        );
                                        let _ = segmented_tab_button(
                                            ui,
                                            &pal,
                                            LucideIcon::SlidersHorizontal,
                                            "Privasi & Paste",
                                            false,
                                            SEG_HEIGHT,
                                        );
                                        let _ = segmented_tab_button(
                                            ui,
                                            &pal,
                                            LucideIcon::Settings,
                                            "Pengaturan Program",
                                            false,
                                            SEG_HEIGHT,
                                        );
                                        let _ = segmented_tab_button(
                                            ui,
                                            &pal,
                                            LucideIcon::Info,
                                            "About",
                                            false,
                                            SEG_HEIGHT,
                                        );
                                    });
                                });
                        });
                    header_rect = hr.response.rect;

                    let fr = egui::TopBottomPanel::bottom("footer_panel")
                        .frame(
                            Frame::new()
                                .fill(pal.surface)
                                .inner_margin(Margin::symmetric(18, 8))
                                .stroke(Stroke::new(1.0_f32, pal.border)),
                        )
                        .show(ctx, |ui| {
                            centered_row(ui, 24.0, |ui| {
                                ui.label(app_info::APP_NAME);
                            });
                        });
                    footer_rect = fr.response.rect;

                    egui::CentralPanel::default()
                        .frame(Frame::new().fill(pal.bg_app).inner_margin(Margin::same(16)))
                        .show(ctx, |ui| {
                            let resp = Frame::new()
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(CornerRadius::same(RADIUS_CARD))
                                .inner_margin(Margin::same(16))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    centered_row(ui, BTN_HEIGHT, |ui| {
                                        ui.label("Daftar Slot Shortcut");
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let _ = primary_icon_button(
                                                ui,
                                                &pal,
                                                LucideIcon::Plus,
                                                "Tambah Slot",
                                                118.0,
                                            );
                                        });
                                    });
                                    ui.add_space(10.0);
                                    let card_inner_w = ui.available_width();
                                    let mut toggle_val = true;
                                    let _ = pill_toggle(ui, &pal, &mut toggle_val);
                                    for summary in &snapshot.slots {
                                        Frame::new()
                                            .fill(pal.surface_muted)
                                            .stroke(Stroke::new(1.0_f32, pal.border))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(14, 10))
                                            .show(ui, |ui| {
                                                ui.set_width((card_inner_w - 28.0).max(200.0));
                                                centered_row(ui, BTN_HEIGHT, |ui| {
                                                    ui.label(&summary.name);
                                                    render_keycap_combo(
                                                        ui,
                                                        &pal,
                                                        "Copy",
                                                        &summary.copy_display,
                                                        pal.primary,
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            let _ = secondary_icon_button(
                                                                ui,
                                                                &pal,
                                                                LucideIcon::Pencil,
                                                                "Edit",
                                                                70.0,
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                });
                            slots_rect = resp.response.rect;
                        });
                });

                rects.push((header_rect, slots_rect, footer_rect));
            }

            let baseline = rects[2];
            for (idx, r) in rects.iter().enumerate().skip(3) {
                assert_eq!(
                    *r, baseline,
                    "Hover sweep caused layout oscillation at step {idx} (dark={dark})"
                );
            }
        }
    }
}
