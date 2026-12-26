use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use nodex_protocol::{DisplayDescriptor, InputEvent, KeyCode, MouseButton};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as RandrExt;
use x11rb::protocol::xproto::{ConnectionExt as XprotoExt, ImageFormat, Window};
use x11rb::protocol::xtest::ConnectionExt as XtestExt;
use x11rb::rust_connection::RustConnection;

use crate::test_source::virtual_display_descriptor;
use crate::{CapturedFrame, DisplayRect, InputInjector, ScreenCapturer};

pub fn lock_screen() -> Result<()> {
    let status = Command::new("loginctl").arg("lock-session").status();
    if status.map(|s| s.success()).unwrap_or(false) {
        return Ok(());
    }
    let _ = Command::new("xdg-screensaver").arg("lock").status();
    Ok(())
}

pub fn is_screen_locked() -> bool {
    let session_id = std::env::var("XDG_SESSION_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "auto".to_string());
    if let Ok(output) = Command::new("loginctl")
        .args(["show-session", &session_id, "-p", "LockedHint", "--value"])
        .output()
    {
        if output.status.success() {
            let val = String::from_utf8_lossy(&output.stdout).trim().to_ascii_lowercase();
            if val == "yes" {
                return true;
            }
            if val == "no" {
                return false;
            }
        }
    }

    if let Ok(output) = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.ScreenSaver",
            "--object-path",
            "/org/gnome/ScreenSaver",
            "--method",
            "org.gnome.ScreenSaver.GetActive",
        ])
        .output()
    {
        if output.status.success() {
            let val = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if val.contains("true") {
                return true;
            }
            if val.contains("false") {
                return false;
            }
        }
    }

    if let Ok(output) = Command::new("xscreensaver-command").arg("-time").output() {
        if output.status.success() {
            let val = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if val.contains("screen locked") {
                return true;
            }
        }
    }

    false
}

pub fn unlock_screen(password: &str) -> crate::UnlockOutcome {
    use crate::UnlockOutcome;

    if !is_screen_locked() {
        return UnlockOutcome::AlreadyUnlocked;
    }

    let mut keys = Vec::with_capacity(password.chars().count());
    for ch in password.chars() {
        let Some(pair) = crate::ascii_char_to_key(ch) else {
            return UnlockOutcome::Failed(
                "Linux X11 自动开锁目前仅支持可打印 ASCII 字符密码".to_string(),
            );
        };
        keys.push(pair);
    }

    let mut injector = match LinuxX11InputInjector::new() {
        Ok(inj) => inj,
        Err(e) => {
            return UnlockOutcome::Failed(format!("无法连接 X11 输入接口：{e}"));
        }
    };
    let rect = DisplayRect::new(0, 0, 1, 1);
    let mods = nodex_protocol::Modifiers::default();

    let send_key = |inj: &mut LinuxX11InputInjector, key: KeyCode, pressed: bool| {
        let _ = inj.inject(
            &InputEvent::Key {
                key,
                pressed,
                modifiers: mods,
            },
            rect,
        );
    };

    // Wake lock-screen password prompt with ShiftLeft
    send_key(&mut injector, KeyCode::ShiftLeft, true);
    std::thread::sleep(Duration::from_millis(20));
    send_key(&mut injector, KeyCode::ShiftLeft, false);
    std::thread::sleep(Duration::from_millis(400));

    for (key, need_shift) in keys {
        if need_shift {
            send_key(&mut injector, KeyCode::ShiftLeft, true);
            std::thread::sleep(Duration::from_millis(10));
        }
        send_key(&mut injector, key, true);
        std::thread::sleep(Duration::from_millis(15));
        send_key(&mut injector, key, false);
        std::thread::sleep(Duration::from_millis(20));
        if need_shift {
            send_key(&mut injector, KeyCode::ShiftLeft, false);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    std::thread::sleep(Duration::from_millis(40));
    send_key(&mut injector, KeyCode::Enter, true);
    std::thread::sleep(Duration::from_millis(20));
    send_key(&mut injector, KeyCode::Enter, false);

    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(250));
        if !is_screen_locked() {
            return UnlockOutcome::Unlocked;
        }
    }

    UnlockOutcome::Failed("已输入密码但屏幕仍处于锁定状态，请检查密码是否正确".to_string())
}

pub fn list_displays() -> Vec<DisplayDescriptor> {
    let Ok((conn, screen_num)) = RustConnection::connect(None) else {
        return vec![virtual_display_descriptor(1280, 720)];
    };
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let mut out = Vec::new();

    if let Ok(cookie) = conn.randr_get_screen_resources_current(root) {
        if let Ok(res) = cookie.reply() {
            for (idx, &crtc) in res.crtcs.iter().enumerate() {
                if let Ok(ic) = conn.randr_get_crtc_info(crtc, res.config_timestamp) {
                    if let Ok(info) = ic.reply() {
                        if info.width > 0 && info.height > 0 {
                            let is_primary = info.x == 0 && info.y == 0;
                            out.push(DisplayDescriptor {
                                id: idx as u32 + 1,
                                name: if is_primary {
                                    format!("主显示器 {} ({}×{})", idx + 1, info.width, info.height)
                                } else {
                                    format!("显示器 {} ({}×{})", idx + 1, info.width, info.height)
                                },
                                origin_x: info.x as i32,
                                origin_y: info.y as i32,
                                width: info.width as u32,
                                height: info.height as u32,
                                logical_width: info.width as u32,
                                logical_height: info.height as u32,
                                is_primary,
                                is_virtual: false,
                            });
                        }
                    }
                }
            }
        }
    }

    if out.is_empty() {
        out.push(DisplayDescriptor {
            id: 1,
            name: format!("X11 屏幕 ({}×{})", screen.width_in_pixels, screen.height_in_pixels),
            origin_x: 0,
            origin_y: 0,
            width: screen.width_in_pixels as u32,
            height: screen.height_in_pixels as u32,
            logical_width: screen.width_in_pixels as u32,
            logical_height: screen.height_in_pixels as u32,
            is_primary: true,
            is_virtual: false,
        });
    }
    out
}

pub struct LinuxX11Capturer {
    conn: RustConnection,
    root: Window,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    frame_interval: Duration,
    start: Instant,
    next_tick: Instant,
}

impl LinuxX11Capturer {
    pub fn start(
        display_id: u32,
        max_width: u32,
        max_height: u32,
        fps: u32,
        _show_cursor: bool,
    ) -> Result<Self> {
        let (conn, screen_num) =
            RustConnection::connect(None).map_err(|e| anyhow!("X11 connect failed: {e}"))?;
        let root = conn.setup().roots[screen_num].root;
        let displays = list_displays();
        let target = displays
            .iter()
            .find(|d| d.id == display_id)
            .or_else(|| displays.first())
            .ok_or_else(|| anyhow!("no X11 displays found"))?;

        let width = target.width.min(if max_width > 0 { max_width } else { target.width }) & !1;
        let height = target.height.min(if max_height > 0 { max_height } else { target.height }) & !1;

        let now = Instant::now();
        Ok(Self {
            conn,
            root,
            x: target.origin_x as i16,
            y: target.origin_y as i16,
            width: width.max(16) as u16,
            height: height.max(16) as u16,
            frame_interval: Duration::from_secs_f64(1.0 / fps.max(1).min(120) as f64),
            start: now,
            next_tick: now,
        })
    }
}

impl ScreenCapturer for LinuxX11Capturer {
    fn next_frame(&mut self, timeout_ms: u32) -> Result<Option<CapturedFrame>> {
        let now = Instant::now();
        if self.next_tick > now {
            let wait = self.next_tick.duration_since(now);
            let max_wait = Duration::from_millis(timeout_ms as u64);
            if wait > max_wait {
                std::thread::sleep(max_wait);
                return Ok(None);
            }
            std::thread::sleep(wait);
        }
        self.next_tick = Instant::now() + self.frame_interval;

        let img = self
            .conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                self.x,
                self.y,
                self.width,
                self.height,
                !0,
            )
            .map_err(|e| anyhow!("x11 get_image send: {e}"))?
            .reply()
            .map_err(|e| anyhow!("x11 get_image reply: {e}"))?;

        let expected = (self.width as usize) * (self.height as usize) * 4;
        let mut bgra = img.data;
        if bgra.len() != expected {
            return Err(anyhow!("unexpected X11 ZPixmap size: {} != {expected}", bgra.len()));
        }
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(Some(CapturedFrame {
            width: self.width as u32,
            height: self.height as u32,
            bgra,
            pts_us: self.start.elapsed().as_micros() as u64,
        }))
    }
}

pub struct LinuxX11InputInjector {
    conn: RustConnection,
    root: Window,
}

impl LinuxX11InputInjector {
    pub fn new() -> Result<Self> {
        let (conn, screen_num) =
            RustConnection::connect(None).map_err(|e| anyhow!("X11 connect failed: {e}"))?;
        let root = conn.setup().roots[screen_num].root;
        Ok(Self { conn, root })
    }
}

impl InputInjector for LinuxX11InputInjector {
    fn inject(&mut self, event: &InputEvent, display_rect: DisplayRect) -> Result<()> {
        const KEY_PRESS: u8 = 2;
        const KEY_RELEASE: u8 = 3;
        const BUTTON_PRESS: u8 = 4;
        const BUTTON_RELEASE: u8 = 5;
        const MOTION_NOTIFY: u8 = 6;

        match event {
            InputEvent::MouseMove { norm_x, norm_y } => {
                let x = display_rect.origin_x
                    + (norm_x.clamp(0.0, 1.0) * display_rect.width as f32).round() as i32;
                let y = display_rect.origin_y
                    + (norm_y.clamp(0.0, 1.0) * display_rect.height as f32).round() as i32;
                let _ = self.conn.xtest_fake_input(
                    MOTION_NOTIFY,
                    0,
                    x11rb::CURRENT_TIME,
                    self.root,
                    x as i16,
                    y as i16,
                    0,
                );
            }
            InputEvent::MouseButton { button, pressed } => {
                let detail = match button {
                    MouseButton::Left => 1,
                    MouseButton::Middle => 2,
                    MouseButton::Right => 3,
                    MouseButton::Back => 8,
                    MouseButton::Forward => 9,
                };
                let ty = if *pressed { BUTTON_PRESS } else { BUTTON_RELEASE };
                let _ = self
                    .conn
                    .xtest_fake_input(ty, detail, x11rb::CURRENT_TIME, self.root, 0, 0, 0);
            }
            InputEvent::MouseScroll { dy, .. } => {
                let detail = if *dy > 0.0 { 4 } else { 5 };
                let _ = self.conn.xtest_fake_input(
                    BUTTON_PRESS,
                    detail,
                    x11rb::CURRENT_TIME,
                    self.root,
                    0,
                    0,
                    0,
                );
                let _ = self.conn.xtest_fake_input(
                    BUTTON_RELEASE,
                    detail,
                    x11rb::CURRENT_TIME,
                    self.root,
                    0,
                    0,
                    0,
                );
            }
            InputEvent::Key { key, pressed, .. } => {
                if let Some(kc) = keycode_to_x11_evdev(*key) {
                    let ty = if *pressed { KEY_PRESS } else { KEY_RELEASE };
                    let _ = self.conn.xtest_fake_input(
                        ty,
                        kc,
                        x11rb::CURRENT_TIME,
                        self.root,
                        0,
                        0,
                        0,
                    );
                }
            }
        }
        let _ = self.conn.flush();
        Ok(())
    }
}

/// Maps `KeyCode` to X11 evdev keycode (Linux kernel scancode + 8).
fn keycode_to_x11_evdev(key: KeyCode) -> Option<u8> {
    Some(match key {
        KeyCode::Escape => 9,
        KeyCode::Digit1 => 10,
        KeyCode::Digit2 => 11,
        KeyCode::Digit3 => 12,
        KeyCode::Digit4 => 13,
        KeyCode::Digit5 => 14,
        KeyCode::Digit6 => 15,
        KeyCode::Digit7 => 16,
        KeyCode::Digit8 => 17,
        KeyCode::Digit9 => 18,
        KeyCode::Digit0 => 19,
        KeyCode::Minus => 20,
        KeyCode::Equal => 21,
        KeyCode::Backspace => 22,
        KeyCode::Tab => 23,
        KeyCode::Q => 24,
        KeyCode::W => 25,
        KeyCode::E => 26,
        KeyCode::R => 27,
        KeyCode::T => 28,
        KeyCode::Y => 29,
        KeyCode::U => 30,
        KeyCode::I => 31,
        KeyCode::O => 32,
        KeyCode::P => 33,
        KeyCode::BracketLeft => 34,
        KeyCode::BracketRight => 35,
        KeyCode::Enter => 36,
        KeyCode::ControlLeft => 37,
        KeyCode::A => 38,
        KeyCode::S => 39,
        KeyCode::D => 40,
        KeyCode::F => 41,
        KeyCode::G => 42,
        KeyCode::H => 43,
        KeyCode::J => 44,
        KeyCode::K => 45,
        KeyCode::L => 46,
        KeyCode::Semicolon => 47,
        KeyCode::Quote => 48,
        KeyCode::Backquote => 49,
        KeyCode::ShiftLeft => 50,
        KeyCode::Backslash => 51,
        KeyCode::Z => 52,
        KeyCode::X => 53,
        KeyCode::C => 54,
        KeyCode::V => 55,
        KeyCode::B => 56,
        KeyCode::N => 57,
        KeyCode::M => 58,
        KeyCode::Comma => 59,
        KeyCode::Period => 60,
        KeyCode::Slash => 61,
        KeyCode::ShiftRight => 62,
        KeyCode::AltLeft => 64,
        KeyCode::Space => 65,
        KeyCode::CapsLock => 66,
        KeyCode::F1 => 67,
        KeyCode::F2 => 68,
        KeyCode::F3 => 69,
        KeyCode::F4 => 70,
        KeyCode::F5 => 71,
        KeyCode::F6 => 72,
        KeyCode::F7 => 73,
        KeyCode::F8 => 74,
        KeyCode::F9 => 75,
        KeyCode::F10 => 76,
        KeyCode::F11 => 95,
        KeyCode::F12 => 96,
        KeyCode::ControlRight => 105,
        KeyCode::AltRight => 108,
        KeyCode::Home => 110,
        KeyCode::ArrowUp => 111,
        KeyCode::PageUp => 112,
        KeyCode::ArrowLeft => 113,
        KeyCode::ArrowRight => 114,
        KeyCode::End => 115,
        KeyCode::ArrowDown => 116,
        KeyCode::PageDown => 117,
        KeyCode::Insert => 118,
        KeyCode::Delete => 119,
        KeyCode::MetaLeft => 133,
        KeyCode::MetaRight => 134,
        _ => return None,
    })
}
