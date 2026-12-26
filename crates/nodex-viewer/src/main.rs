#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod client;
mod hud;
mod keymap;
mod renderer;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::{Parser, ValueEnum};
use nodex_crypto::default_data_dir;
use nodex_protocol::{
    AuthSecretKind, InputEvent, KeyCode, Modifiers, MouseButton, StreamConfig, VideoCodec,
};
use tokio::sync::mpsc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton as WMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode as WKey, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::client::{spawn_client_thread, ClientCommand, SharedViewerState, ViewerConnectOptions};
use crate::hud::HudAction;
use crate::keymap::{effective_modifiers, translate_key_event, TranslatedKey};
use crate::renderer::GpuRenderer;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CodecArg {
    Hevc,
    H264,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AuthKindArg {
    Pairing,
    Password,
}

#[derive(Debug, Parser)]
#[command(name = "nodex-viewer", about = "NodeX native GPU remote desktop viewer")]
struct Args {
    /// Target host socket address (e.g. 127.0.0.1:45880)
    #[arg(long)]
    addr: SocketAddr,

    /// Display name for the window title
    #[arg(long, default_value = "NodeX Remote")]
    name: String,

    /// Expected server Ed25519 SHA-256 fingerprint (optional for initial TOFU pairing)
    #[arg(long)]
    fingerprint: Option<String>,

    /// Pairing code or unattended password (or pass via --secret-stdin)
    #[arg(long)]
    pairing_code: Option<String>,

    /// Secret type for SPAKE2 pairing: pairing (6-digit code) or password (unattended)
    #[arg(long, value_enum, default_value_t = AuthKindArg::Pairing)]
    auth_kind: AuthKindArg,

    /// Read pairing secret from stdin (safer when launched from UI)
    #[arg(long, default_value_t = false)]
    secret_stdin: bool,

    /// Preferred video codec
    #[arg(long, value_enum, default_value_t = CodecArg::H264)]
    codec: CodecArg,

    /// Target FPS (30 / 60 / 120)
    #[arg(long, default_value_t = 60)]
    fps: u32,

    /// Target bitrate in kbps
    #[arg(long, default_value_t = 16_000)]
    bitrate_kbps: u32,

    /// Enable 4:4:4 crisp text mode hint
    #[arg(long, default_value_t = false)]
    chroma_444: bool,

    /// Show remote host mouse cursor in captured video stream
    #[arg(long, default_value_t = false)]
    show_cursor: bool,

    /// Mark session as localhost loopback
    #[arg(long, default_value_t = false)]
    loopback: bool,

    /// Override persistent data directory
    #[arg(long)]
    data_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy)]
enum UserEvent {
    Wake,
}

struct ViewerApp {
    opts: ViewerConnectOptions,
    shared: SharedViewerState,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<GpuRenderer>,
    cmd_tx: Option<mpsc::UnboundedSender<ClientCommand>>,
    modifiers: ModifiersState,
    pressed_remote_keys: HashSet<KeyCode>,
    active_physical_keys: HashMap<WKey, KeyCode>,
    pointer_over_hud: bool,
    last_cursor: (f32, f32),
    pending_mouse_move: Option<(f32, f32)>,
    last_mouse_sent: Instant,
}

fn is_remote_modifier_key(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::MetaLeft
            | KeyCode::MetaRight
    )
}

fn release_all_remote_keys(
    cmd_tx: &Option<mpsc::UnboundedSender<ClientCommand>>,
    pressed_remote_keys: &mut HashSet<KeyCode>,
    active_physical_keys: &mut HashMap<WKey, KeyCode>,
    modifiers: &mut ModifiersState,
) {
    active_physical_keys.clear();
    if let Some(tx) = cmd_tx {
        let mut non_mods = Vec::new();
        let mut mods = Vec::new();
        for key in pressed_remote_keys.drain() {
            if is_remote_modifier_key(key) {
                mods.push(key);
            } else {
                non_mods.push(key);
            }
        }
        for key in non_mods {
            let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                key,
                pressed: false,
                modifiers: Modifiers::default(),
            }));
        }
        for key in mods {
            let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                key,
                pressed: false,
                modifiers: Modifiers::default(),
            }));
        }
    } else {
        pressed_remote_keys.clear();
    }
    *modifiers = ModifiersState::default();
}

impl ViewerApp {
    fn sync_remote_os_now(&mut self) {
        if let Some(renderer) = self.renderer.as_mut() {
            if !renderer.hud.swap_cmd_ctrl_manual {
                let server_os = self.shared.telemetry.lock().unwrap().server_os.clone();
                if !server_os.is_empty() {
                    renderer.hud.sync_remote_os(&server_os);
                }
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for ViewerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("NodeX · {}", self.opts.device_name))
            .with_inner_size(LogicalSize::new(1280.0, 760.0))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        let renderer = GpuRenderer::new(
            window.clone(),
            self.opts.initial_stream.clone(),
            self.opts.is_loopback,
        )
        .expect("init wgpu renderer");

        let proxy = self.proxy.clone();
        let wake = Arc::new(move || {
            let _ = proxy.send_event(UserEvent::Wake);
        });
        let cmd_tx = spawn_client_thread(self.opts.clone(), self.shared.clone(), wake);

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.cmd_tx = Some(cmd_tx);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: UserEvent) {
        self.sync_remote_os_now();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let (Some(window), Some(renderer)) = (self.window.as_ref(), self.renderer.as_mut()) else {
            return;
        };

        let egui_consumed = renderer.on_window_event(window, &event);

        match event {
            WindowEvent::CloseRequested => {
                if let Some(tx) = &self.cmd_tx {
                    let _ = tx.send(ClientCommand::Disconnect);
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                renderer.resize(size.width, size.height);
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                window.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                if !focused {
                    release_all_remote_keys(
                        &self.cmd_tx,
                        &mut self.pressed_remote_keys,
                        &mut self.active_physical_keys,
                        &mut self.modifiers,
                    );
                } else {
                    if !renderer.hud.swap_cmd_ctrl_manual {
                        let server_os = self.shared.telemetry.lock().unwrap().server_os.clone();
                        if !server_os.is_empty() {
                            renderer.hud.sync_remote_os(&server_os);
                        }
                    }
                    if renderer.hud.clipboard_sync {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::SyncClipboardNow);
                        }
                    }
                }
                window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.last_cursor = (position.x as f32, position.y as f32);
                if !egui_consumed && !self.pointer_over_hud && renderer.hud.input_enabled {
                    let (vx, vy, vw, vh) = renderer.video_viewport_rect();
                    let nx = ((position.x as f32 - vx) / vw).clamp(0.0, 1.0);
                    let ny = ((position.y as f32 - vy) / vh).clamp(0.0, 1.0);
                    if self.last_mouse_sent.elapsed() >= Duration::from_millis(8) {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::Input(InputEvent::MouseMove {
                                norm_x: nx,
                                norm_y: ny,
                            }));
                        }
                        self.pending_mouse_move = None;
                        self.last_mouse_sent = Instant::now();
                    } else {
                        self.pending_mouse_move = Some((nx, ny));
                    }
                }
                if egui_consumed || self.pointer_over_hud {
                    window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if !egui_consumed && !self.pointer_over_hud && renderer.hud.input_enabled {
                    if let Some((nx, ny)) = self.pending_mouse_move.take() {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::Input(InputEvent::MouseMove {
                                norm_x: nx,
                                norm_y: ny,
                            }));
                        }
                        self.last_mouse_sent = Instant::now();
                    }
                    let mb = match button {
                        WMouseButton::Left => Some(MouseButton::Left),
                        WMouseButton::Right => Some(MouseButton::Right),
                        WMouseButton::Middle => Some(MouseButton::Middle),
                        WMouseButton::Back => Some(MouseButton::Back),
                        WMouseButton::Forward => Some(MouseButton::Forward),
                        _ => None,
                    };
                    if let Some(btn) = mb {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::Input(InputEvent::MouseButton {
                                button: btn,
                                pressed: state == ElementState::Pressed,
                            }));
                        }
                    }
                }
                window.request_redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_consumed && !self.pointer_over_hud && renderer.hud.input_enabled {
                    if let Some((nx, ny)) = self.pending_mouse_move.take() {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::Input(InputEvent::MouseMove {
                                norm_x: nx,
                                norm_y: ny,
                            }));
                        }
                        self.last_mouse_sent = Instant::now();
                    }
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y * 24.0),
                        MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                    };
                    if let Some(tx) = &self.cmd_tx {
                        let _ = tx.send(ClientCommand::Input(InputEvent::MouseScroll { dx, dy }));
                    }
                }
                window.request_redraw();
            }
            WindowEvent::KeyboardInput {
                event: key_ev,
                is_synthetic,
                ..
            } => {
                if is_synthetic && key_ev.state == ElementState::Pressed {
                    return;
                }

                // Emergency disconnect hotkey: Cmd+Shift+Esc or Ctrl+Shift+Esc
                if key_ev.state == ElementState::Pressed
                    && key_ev.physical_key == PhysicalKey::Code(WKey::Escape)
                    && self.modifiers.shift_key()
                    && (self.modifiers.super_key() || self.modifiers.control_key())
                {
                    if let Some(tx) = &self.cmd_tx {
                        let _ = tx.send(ClientCommand::Disconnect);
                    }
                    event_loop.exit();
                    return;
                }

                if !egui_consumed && renderer.hud.input_enabled {
                    if !renderer.hud.swap_cmd_ctrl_manual
                        && renderer.hud.last_synced_remote_os.is_empty()
                    {
                        let server_os = self.shared.telemetry.lock().unwrap().server_os.clone();
                        if !server_os.is_empty() {
                            renderer.hud.sync_remote_os(&server_os);
                        }
                    }
                    if let PhysicalKey::Code(code) = key_ev.physical_key {
                        let pressed = key_ev.state == ElementState::Pressed;
                        let swap = renderer.hud.swap_cmd_ctrl;
                        if !pressed {
                            if let Some(active_key) = self.active_physical_keys.remove(&code) {
                                let modifiers = effective_modifiers(
                                    self.modifiers,
                                    active_key,
                                    false,
                                    &self.pressed_remote_keys,
                                    swap,
                                );
                                self.pressed_remote_keys.remove(&active_key);
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                                        key: active_key,
                                        pressed: false,
                                        modifiers,
                                    }));
                                }
                                window.request_redraw();
                                return;
                            }
                        }
                        match translate_key_event(code, &key_ev.logical_key, swap) {
                            TranslatedKey::Ignore => {}
                            TranslatedKey::ShiftedTap(tap_key) => {
                                if pressed {
                                    let base_mods = effective_modifiers(
                                        self.modifiers,
                                        tap_key,
                                        true,
                                        &self.pressed_remote_keys,
                                        swap,
                                    );
                                    let shift_already_held = base_mods.shift;
                                    let mut shifted_mods = base_mods;
                                    shifted_mods.shift = true;
                                    if let Some(tx) = &self.cmd_tx {
                                        if !shift_already_held {
                                            let _ =
                                                tx.send(ClientCommand::Input(InputEvent::Key {
                                                    key: KeyCode::ShiftLeft,
                                                    pressed: true,
                                                    modifiers: shifted_mods,
                                                }));
                                        }
                                        let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                                            key: tap_key,
                                            pressed: true,
                                            modifiers: shifted_mods,
                                        }));
                                        let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                                            key: tap_key,
                                            pressed: false,
                                            modifiers: shifted_mods,
                                        }));
                                        if !shift_already_held {
                                            let mut restored_mods = base_mods;
                                            restored_mods.shift = false;
                                            let _ =
                                                tx.send(ClientCommand::Input(InputEvent::Key {
                                                    key: KeyCode::ShiftLeft,
                                                    pressed: false,
                                                    modifiers: restored_mods,
                                                }));
                                        }
                                    }
                                }
                            }
                            TranslatedKey::Key(key) => {
                                let modifiers = effective_modifiers(
                                    self.modifiers,
                                    key,
                                    pressed,
                                    &self.pressed_remote_keys,
                                    swap,
                                );
                                if pressed {
                                    if let Some(prev) = self.active_physical_keys.insert(code, key) {
                                        if prev != key {
                                            self.pressed_remote_keys.remove(&prev);
                                            if let Some(tx) = &self.cmd_tx {
                                                let _ = tx.send(ClientCommand::Input(
                                                    InputEvent::Key {
                                                        key: prev,
                                                        pressed: false,
                                                        modifiers,
                                                    },
                                                ));
                                            }
                                        }
                                    }
                                    self.pressed_remote_keys.insert(key);
                                } else {
                                    self.pressed_remote_keys.remove(&key);
                                }
                                if pressed
                                    && key == KeyCode::V
                                    && (modifiers.ctrl || modifiers.meta)
                                    && renderer.hud.clipboard_sync
                                {
                                    if let Some(tx) = &self.cmd_tx {
                                        let _ = tx.send(ClientCommand::SyncClipboardNow);
                                    }
                                }
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::Input(InputEvent::Key {
                                        key,
                                        pressed,
                                        modifiers,
                                    }));
                                }
                            }
                        }
                    }
                }
                window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => {
                if let Some(tx) = &self.cmd_tx {
                    let _ = tx.send(ClientCommand::SendFile(path));
                }
            }
            WindowEvent::RedrawRequested => {
                if self.last_mouse_sent.elapsed() >= Duration::from_millis(8) {
                    if let Some((nx, ny)) = self.pending_mouse_move.take() {
                        if let Some(tx) = &self.cmd_tx {
                            let _ = tx.send(ClientCommand::Input(InputEvent::MouseMove {
                                norm_x: nx,
                                norm_y: ny,
                            }));
                        }
                        self.last_mouse_sent = Instant::now();
                    }
                }
                if let Some(frame) = self.shared.latest_frame.lock().unwrap().take() {
                    renderer.upload_frame(&frame);
                }
                let tel = self.shared.telemetry.lock().unwrap().clone();
                let mut wants_repaint = false;
                let mut keymap_toggled = false;
                if let Ok((actions, over_hud, egui_wants_repaint)) = renderer.render(window, &tel) {
                    self.pointer_over_hud = over_hud;
                    wants_repaint = egui_wants_repaint;
                    for act in actions {
                        match act {
                            HudAction::UpdateStream(cfg) => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::UpdateStream(cfg));
                                }
                            }
                            HudAction::SelectDisplay(id) => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::SelectDisplay(id));
                                }
                            }
                            HudAction::RequestKeyFrame => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::RequestKeyFrame);
                                }
                            }
                            HudAction::LockRemoteScreen => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::LockRemoteScreen);
                                }
                            }
                            HudAction::UnlockRemoteScreen => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::UnlockRemoteScreen);
                                }
                            }
                            HudAction::SetClipboardSync(enabled) => {
                                if let Some(tx) = &self.cmd_tx {
                                    let _ = tx.send(ClientCommand::SetClipboardSync(enabled));
                                }
                            }
                            HudAction::KeymapToggled => {
                                keymap_toggled = true;
                            }
                            HudAction::Disconnect => {
                                if let Some(tx) = &self.cmd_tx {
                                    if renderer.hud.lock_on_disconnect {
                                        let _ = tx.send(ClientCommand::LockRemoteScreen);
                                    }
                                    let _ = tx.send(ClientCommand::Disconnect);
                                }
                                event_loop.exit();
                                return;
                            }
                        }
                    }
                }
                if keymap_toggled {
                    release_all_remote_keys(
                        &self.cmd_tx,
                        &mut self.pressed_remote_keys,
                        &mut self.active_physical_keys,
                        &mut self.modifiers,
                    );
                }
                if wants_repaint || self.pending_mouse_move.is_some() {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args = Args::parse();
    let pairing_secret = if args.secret_stdin {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        let trimmed = buf.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else {
        args.pairing_code
    };

    let codec = match args.codec {
        CodecArg::Hevc => VideoCodec::Hevc,
        CodecArg::H264 => VideoCodec::H264,
    };

    let auth_kind = match args.auth_kind {
        AuthKindArg::Pairing => AuthSecretKind::PairingCode,
        AuthKindArg::Password => AuthSecretKind::UnattendedPassword,
    };

    let opts = ViewerConnectOptions {
        addr: args.addr,
        device_name: args.name,
        expected_fingerprint: args.fingerprint,
        pairing_secret,
        auth_kind,
        data_dir: args.data_dir.unwrap_or_else(default_data_dir),
        initial_stream: StreamConfig {
            codec,
            fps: args.fps,
            bitrate_kbps: args.bitrate_kbps,
            chroma_444: args.chroma_444,
            display_id: 0,
            show_cursor: args.show_cursor,
            max_width: 1920,
            max_height: 1080,
        },
        is_loopback: args.loopback || args.addr.ip().is_loopback(),
    };

    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let mut app = ViewerApp {
        opts,
        shared: SharedViewerState::default(),
        proxy,
        window: None,
        renderer: None,
        cmd_tx: None,
        modifiers: ModifiersState::default(),
        pressed_remote_keys: HashSet::new(),
        active_physical_keys: HashMap::new(),
        pointer_over_hud: false,
        last_cursor: (0.0, 0.0),
        pending_mouse_move: None,
        last_mouse_sent: Instant::now() - Duration::from_secs(1),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}
