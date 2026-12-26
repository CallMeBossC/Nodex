use std::ffi::{c_char, c_void, CStr};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use nodex_protocol::{DisplayDescriptor, InputEvent, KeyCode, MouseButton, VideoCodec};

use crate::{
    CapturedFrame, DecodedFrame, DisplayRect, EncodedPacket, InputInjector, PermissionStatus,
    ScreenCapturer, VideoDecoder, VideoEncoder,
};

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct NodeXDisplayInfo {
    display_id: u32,
    origin_x: i32,
    origin_y: i32,
    pixel_width: u32,
    pixel_height: u32,
    logical_width: u32,
    logical_height: u32,
    is_primary: i32,
    is_virtual: i32,
}

type FrameCb = extern "C" fn(*mut c_void, *const u8, u32, u32, u64);
type EncodedCb = extern "C" fn(*mut c_void, *const u8, usize, u64, i32);

extern "C" {
    fn nodex_macos_has_screen_permission() -> i32;
    fn nodex_macos_has_accessibility_permission() -> i32;
    fn nodex_macos_open_settings(kind: i32) -> i32;
    fn nodex_macos_list_displays(out: *mut NodeXDisplayInfo, max_count: i32) -> i32;
    fn nodex_macos_lock_screen();
    fn nodex_macos_is_screen_locked() -> i32;
    fn nodex_macos_wake_display();
    fn nodex_macos_has_physical_display() -> i32;
    fn nodex_macos_ensure_virtual_display(width: u32, height: u32, fps: u32) -> u32;
    fn nodex_macos_destroy_virtual_display();
    fn nodex_macos_virtual_display_id() -> u32;
    fn nodex_macos_clipboard_change_count() -> i64;

    fn nodex_sc_start(
        display_id: u32,
        width: u32,
        height: u32,
        fps: u32,
        show_cursor: i32,
        cb: FrameCb,
        user_data: *mut c_void,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> *mut c_void;
    fn nodex_sc_is_stopped(
        handle: *mut c_void,
        err_buf: *mut c_char,
        err_buf_len: usize,
    ) -> i32;
    fn nodex_sc_stop(handle: *mut c_void);

    fn nodex_vt_enc_create(
        width: u32,
        height: u32,
        codec_type: i32,
        fps: u32,
        bitrate_bps: u32,
        chroma_444: i32,
        cb: EncodedCb,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn nodex_vt_enc_encode(
        handle: *mut c_void,
        bgra: *const u8,
        width: u32,
        height: u32,
        stride: u32,
        pts_us: u64,
        force_keyframe: i32,
    ) -> i32;
    fn nodex_vt_enc_set_bitrate(handle: *mut c_void, bitrate_bps: u32) -> i32;
    fn nodex_vt_enc_destroy(handle: *mut c_void);

    fn nodex_vt_dec_create(codec_type: i32, cb: FrameCb, user_data: *mut c_void) -> *mut c_void;
    fn nodex_vt_dec_decode(
        handle: *mut c_void,
        annexb_data: *const u8,
        len: usize,
        pts_us: u64,
    ) -> i32;
    fn nodex_vt_dec_destroy(handle: *mut c_void);

    fn nodex_input_mouse_move(x: f64, y: f64, button_mask: u32);
    fn nodex_input_mouse_button(x: f64, y: f64, button: u32, pressed: i32, click_count: i32);
    fn nodex_input_scroll(dx: f64, dy: f64);
    fn nodex_input_key(vk_code: u16, pressed: i32, modifiers_mask: u32);
    fn nodex_input_key_unicode(vk_code: u16, utf16_char: u16, pressed: i32, modifiers_mask: u32);
    fn nodex_input_unicode_str(chars: *const u16, len: usize);
}

pub fn check_permissions() -> PermissionStatus {
    unsafe {
        PermissionStatus {
            screen_recording: nodex_macos_has_screen_permission() != 0,
            accessibility: nodex_macos_has_accessibility_permission() != 0,
            platform: "macos".to_string(),
        }
    }
}

pub fn open_permission_settings(kind: &str) -> Result<()> {
    let code = match kind {
        "screen" | "screen_recording" => 0,
        "accessibility" | "input" => 1,
        other => return Err(anyhow!("unknown permission kind: {other}")),
    };
    let rc = unsafe { nodex_macos_open_settings(code) };
    if rc == 0 {
        Ok(())
    } else {
        Err(anyhow!("failed to open macOS System Settings for {kind}"))
    }
}

pub fn lock_screen() -> Result<()> {
    unsafe { nodex_macos_lock_screen() };
    Ok(())
}

pub fn is_screen_locked() -> bool {
    unsafe { nodex_macos_is_screen_locked() != 0 }
}

pub fn unlock_screen(password: &str) -> crate::UnlockOutcome {
    use crate::UnlockOutcome;
    if unsafe { nodex_macos_has_accessibility_permission() == 0 } {
        return UnlockOutcome::Failed(
            "macOS 被控端未授予「辅助功能」权限，无法自动输入开锁密码".to_string(),
        );
    }

    wake_display();
    std::thread::sleep(Duration::from_millis(350));

    if !is_screen_locked() {
        return UnlockOutcome::AlreadyUnlocked;
    }

    // Use ShiftLeft (0x38) rather than Escape so an empty lock-screen password field
    // is never sent back to sleep.
    unsafe {
        nodex_input_key(0x38, 1, 0);
        std::thread::sleep(Duration::from_millis(20));
        nodex_input_key(0x38, 0, 0);
    }
    std::thread::sleep(Duration::from_millis(350));

    for ch in password.chars() {
        if let Some((key, need_shift)) = crate::ascii_char_to_key(ch) {
            if let Some(vk) = keycode_to_macos_vk(key) {
                let mut u16_buf = [0u16; 2];
                let encoded = ch.encode_utf16(&mut u16_buf);
                let unit = encoded.first().copied().unwrap_or(0);
                let mods = if need_shift { 1u32 } else { 0u32 };
                unsafe {
                    nodex_input_key_unicode(vk, unit, 1, mods);
                    std::thread::sleep(Duration::from_millis(15));
                    nodex_input_key_unicode(vk, unit, 0, mods);
                }
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
        }
        let mut u16_buf = [0u16; 2];
        let encoded = ch.encode_utf16(&mut u16_buf);
        unsafe {
            nodex_input_unicode_str(encoded.as_ptr(), encoded.len());
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    std::thread::sleep(Duration::from_millis(40));
    unsafe {
        nodex_input_key(0x24, 1, 0);
        std::thread::sleep(Duration::from_millis(20));
        nodex_input_key(0x24, 0, 0);
    }

    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(250));
        if !is_screen_locked() {
            return UnlockOutcome::Unlocked;
        }
    }

    UnlockOutcome::Failed("已输入密码但屏幕仍处于锁定状态，请检查密码是否正确".to_string())
}

pub fn wake_display() {
    unsafe { nodex_macos_wake_display() };
}

pub fn has_physical_display() -> bool {
    unsafe { nodex_macos_has_physical_display() != 0 }
}

pub fn ensure_virtual_display(width: u32, height: u32, fps: u32) -> Result<u32> {
    let id = unsafe { nodex_macos_ensure_virtual_display(width, height, fps) };
    if id == 0 {
        Err(anyhow!("failed to create macOS virtual display via CGVirtualDisplay"))
    } else {
        Ok(id)
    }
}

pub fn destroy_virtual_display() {
    unsafe { nodex_macos_destroy_virtual_display() };
}

pub fn virtual_display_id() -> Option<u32> {
    let id = unsafe { nodex_macos_virtual_display_id() };
    if id == 0 {
        None
    } else {
        Some(id)
    }
}

pub fn clipboard_change_count() -> Option<i64> {
    let v = unsafe { nodex_macos_clipboard_change_count() };
    if v >= 0 {
        Some(v)
    } else {
        None
    }
}

pub fn list_displays() -> Vec<DisplayDescriptor> {
    let mut raw = [NodeXDisplayInfo::default(); 16];
    let count = unsafe { nodex_macos_list_displays(raw.as_mut_ptr(), 16) };
    if count <= 0 {
        return Vec::new();
    }
    raw[..count as usize]
        .iter()
        .enumerate()
        .map(|(idx, d)| {
            let is_virtual = d.is_virtual != 0;
            let name = if is_virtual {
                format!("虚拟显示器 ({}×{})", d.pixel_width, d.pixel_height)
            } else if d.is_primary != 0 {
                format!("主显示器 {} ({}×{})", idx + 1, d.pixel_width, d.pixel_height)
            } else {
                format!("显示器 {} ({}×{})", idx + 1, d.pixel_width, d.pixel_height)
            };
            DisplayDescriptor {
                id: d.display_id,
                name,
                origin_x: d.origin_x,
                origin_y: d.origin_y,
                width: d.pixel_width,
                height: d.pixel_height,
                logical_width: d.logical_width,
                logical_height: d.logical_height,
                is_primary: d.is_primary != 0,
                is_virtual,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// ScreenCaptureKit Capturer
// ---------------------------------------------------------------------------

struct CaptureCallbackCtx {
    tx: mpsc::SyncSender<CapturedFrame>,
}

extern "C" fn capture_trampoline(
    user_data: *mut c_void,
    bgra: *const u8,
    width: u32,
    height: u32,
    pts_us: u64,
) {
    if user_data.is_null() || bgra.is_null() {
        return;
    }
    let ctx = unsafe { &*(user_data as *const CaptureCallbackCtx) };
    let len = (width as usize) * (height as usize) * 4;
    let slice = unsafe { std::slice::from_raw_parts(bgra, len) };
    // Non-blocking try_send keeps capture latency bounded (drops oldest when encoder falls behind).
    let _ = ctx.tx.try_send(CapturedFrame {
        width,
        height,
        bgra: slice.to_vec(),
        pts_us,
    });
}

pub struct MacScreenCapturer {
    handle: *mut c_void,
    rx: mpsc::Receiver<CapturedFrame>,
    _ctx: Box<CaptureCallbackCtx>,
}

unsafe impl Send for MacScreenCapturer {}

impl MacScreenCapturer {
    pub fn start(
        display_id: u32,
        width: u32,
        height: u32,
        fps: u32,
        show_cursor: bool,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = Box::new(CaptureCallbackCtx { tx });
        let ctx_ptr = ctx.as_ref() as *const CaptureCallbackCtx as *mut c_void;
        let mut err_buf = [0u8; 512];
        let handle = unsafe {
            nodex_sc_start(
                display_id,
                width,
                height,
                fps,
                i32::from(show_cursor),
                capture_trampoline,
                ctx_ptr,
                err_buf.as_mut_ptr() as *mut c_char,
                err_buf.len(),
            )
        };
        if handle.is_null() {
            let msg = unsafe {
                CStr::from_ptr(err_buf.as_ptr() as *const c_char)
                    .to_string_lossy()
                    .trim()
                    .to_string()
            };
            if msg.is_empty() {
                return Err(anyhow!(
                    "ScreenCaptureKit failed to start (check macOS 屏幕录制 permission)"
                ));
            }
            return Err(anyhow!("{msg}"));
        }
        Ok(Self {
            handle,
            rx,
            _ctx: ctx,
        })
    }
}

impl ScreenCapturer for MacScreenCapturer {
    fn next_frame(&mut self, timeout_ms: u32) -> Result<Option<CapturedFrame>> {
        match self.rx.recv_timeout(Duration::from_millis(timeout_ms as u64)) {
            Ok(mut latest) => {
                while let Ok(newer) = self.rx.try_recv() {
                    latest = newer;
                }
                Ok(Some(latest))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let mut err_buf = [0u8; 512];
                let stopped = unsafe {
                    nodex_sc_is_stopped(
                        self.handle,
                        err_buf.as_mut_ptr() as *mut c_char,
                        err_buf.len(),
                    )
                };
                if stopped != 0 {
                    let msg = unsafe {
                        CStr::from_ptr(err_buf.as_ptr() as *const c_char)
                            .to_string_lossy()
                            .trim()
                            .to_string()
                    };
                    if msg.is_empty() {
                        return Err(anyhow!("ScreenCaptureKit stream stopped"));
                    }
                    return Err(anyhow!("{msg}"));
                }
                Ok(None)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(anyhow!("ScreenCaptureKit stream disconnected"))
            }
        }
    }
}

impl Drop for MacScreenCapturer {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { nodex_sc_stop(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

// ---------------------------------------------------------------------------
// VideoToolbox Encoder
// ---------------------------------------------------------------------------

struct EncCallbackCtx {
    codec: VideoCodec,
    output: Mutex<Option<EncodedPacket>>,
}

extern "C" fn encoded_trampoline(
    user_data: *mut c_void,
    annexb_data: *const u8,
    len: usize,
    pts_us: u64,
    is_keyframe: i32,
) {
    if user_data.is_null() || annexb_data.is_null() || len == 0 {
        return;
    }
    let ctx = unsafe { &*(user_data as *const EncCallbackCtx) };
    let slice = unsafe { std::slice::from_raw_parts(annexb_data, len) };
    let mut guard = ctx.output.lock().unwrap();
    *guard = Some(EncodedPacket {
        codec: ctx.codec,
        is_keyframe: is_keyframe != 0,
        pts_us,
        data: slice.to_vec(),
    });
}

pub struct VtEncoder {
    handle: *mut c_void,
    codec: VideoCodec,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    chroma_444: bool,
    ctx: Box<EncCallbackCtx>,
}

unsafe impl Send for VtEncoder {}

impl VtEncoder {
    pub fn new(
        width: u32,
        height: u32,
        codec: VideoCodec,
        fps: u32,
        bitrate_kbps: u32,
        chroma_444: bool,
    ) -> Result<Self> {
        let w = (width / 2) * 2;
        let h = (height / 2) * 2;
        let ctx = Box::new(EncCallbackCtx {
            codec,
            output: Mutex::new(None),
        });
        let ctx_ptr = ctx.as_ref() as *const EncCallbackCtx as *mut c_void;
        let handle = unsafe {
            nodex_vt_enc_create(
                w,
                h,
                codec.as_u8() as i32,
                fps,
                bitrate_kbps.saturating_mul(1000),
                i32::from(chroma_444),
                encoded_trampoline,
                ctx_ptr,
            )
        };
        if handle.is_null() {
            return Err(anyhow!(
                "VideoToolbox failed to create {:?} encoder for {}x{}",
                codec,
                w,
                h
            ));
        }
        Ok(Self {
            handle,
            codec,
            width: w,
            height: h,
            fps,
            bitrate_kbps,
            chroma_444,
            ctx,
        })
    }

    fn recreate(&mut self, width: u32, height: u32) -> Result<()> {
        if !self.handle.is_null() {
            unsafe { nodex_vt_enc_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
        }
        let w = (width / 2) * 2;
        let h = (height / 2) * 2;
        let ctx_ptr = self.ctx.as_ref() as *const EncCallbackCtx as *mut c_void;
        let handle = unsafe {
            nodex_vt_enc_create(
                w,
                h,
                self.codec.as_u8() as i32,
                self.fps,
                self.bitrate_kbps.saturating_mul(1000),
                i32::from(self.chroma_444),
                encoded_trampoline,
                ctx_ptr,
            )
        };
        if handle.is_null() {
            return Err(anyhow!("failed to recreate VideoToolbox encoder for {w}x{h}"));
        }
        self.handle = handle;
        self.width = w;
        self.height = h;
        Ok(())
    }
}

impl VideoEncoder for VtEncoder {
    fn encode(
        &mut self,
        frame: &CapturedFrame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedPacket>> {
        let w = (frame.width / 2) * 2;
        let h = (frame.height / 2) * 2;
        if w != self.width || h != self.height {
            self.recreate(w, h)?;
        }
        self.ctx.output.lock().unwrap().take();
        let stride = frame.width * 4;
        let rc = unsafe {
            nodex_vt_enc_encode(
                self.handle,
                frame.bgra.as_ptr(),
                w,
                h,
                stride,
                frame.pts_us,
                i32::from(force_keyframe),
            )
        };
        if rc != 0 {
            return Err(anyhow!("VideoToolbox encode failed with OSStatus {rc}"));
        }
        Ok(self.ctx.output.lock().unwrap().take())
    }

    fn set_bitrate(&mut self, bitrate_kbps: u32) -> Result<()> {
        self.bitrate_kbps = bitrate_kbps;
        let rc = unsafe { nodex_vt_enc_set_bitrate(self.handle, bitrate_kbps.saturating_mul(1000)) };
        if rc != 0 {
            return Err(anyhow!("VideoToolbox set_bitrate failed with OSStatus {rc}"));
        }
        Ok(())
    }

    fn codec(&self) -> VideoCodec {
        self.codec
    }
}

impl Drop for VtEncoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { nodex_vt_enc_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

// ---------------------------------------------------------------------------
// VideoToolbox Decoder
// ---------------------------------------------------------------------------

struct DecCallbackCtx {
    output: Mutex<Option<DecodedFrame>>,
}

extern "C" fn decoded_trampoline(
    user_data: *mut c_void,
    bgra: *const u8,
    width: u32,
    height: u32,
    pts_us: u64,
) {
    if user_data.is_null() || bgra.is_null() {
        return;
    }
    let ctx = unsafe { &*(user_data as *const DecCallbackCtx) };
    let len = (width as usize) * (height as usize) * 4;
    let slice = unsafe { std::slice::from_raw_parts(bgra, len) };
    let mut guard = ctx.output.lock().unwrap();
    *guard = Some(DecodedFrame {
        width,
        height,
        bgra: slice.to_vec(),
        pts_us,
    });
}

pub struct VtDecoder {
    handle: *mut c_void,
    codec: VideoCodec,
    ctx: Box<DecCallbackCtx>,
}

unsafe impl Send for VtDecoder {}

impl VtDecoder {
    pub fn new(codec: VideoCodec) -> Result<Self> {
        let ctx = Box::new(DecCallbackCtx {
            output: Mutex::new(None),
        });
        let ctx_ptr = ctx.as_ref() as *const DecCallbackCtx as *mut c_void;
        let handle = unsafe { nodex_vt_dec_create(codec.as_u8() as i32, decoded_trampoline, ctx_ptr) };
        if handle.is_null() {
            return Err(anyhow!("failed to create VideoToolbox decoder for {:?}", codec));
        }
        Ok(Self { handle, codec, ctx })
    }
}

impl VideoDecoder for VtDecoder {
    fn decode(&mut self, data: &[u8], pts_us: u64) -> Result<Option<DecodedFrame>> {
        self.ctx.output.lock().unwrap().take();
        let rc = unsafe { nodex_vt_dec_decode(self.handle, data.as_ptr(), data.len(), pts_us) };
        if rc != 0 {
            return Err(anyhow!("VideoToolbox decode failed with OSStatus {rc}"));
        }
        Ok(self.ctx.output.lock().unwrap().take())
    }

    fn codec(&self) -> VideoCodec {
        self.codec
    }
}

impl Drop for VtDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { nodex_vt_dec_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

// ---------------------------------------------------------------------------
// CGEvent Input Injector
// ---------------------------------------------------------------------------

pub struct MacInputInjector {
    last_x: f64,
    last_y: f64,
    button_mask: u32,
}

impl Default for MacInputInjector {
    fn default() -> Self {
        Self::new()
    }
}

impl MacInputInjector {
    pub fn new() -> Self {
        Self {
            last_x: 100.0,
            last_y: 100.0,
            button_mask: 0,
        }
    }
}

impl InputInjector for MacInputInjector {
    fn inject(&mut self, event: &InputEvent, display_rect: DisplayRect) -> Result<()> {
        match event {
            InputEvent::MouseMove { norm_x, norm_y } => {
                // CGEventPost expects logical coordinates relative to global display origin!
                self.last_x = (display_rect.origin_x as f64)
                    + (norm_x.clamp(0.0, 1.0) as f64) * (display_rect.width as f64);
                self.last_y = (display_rect.origin_y as f64)
                    + (norm_y.clamp(0.0, 1.0) as f64) * (display_rect.height as f64);
                unsafe { nodex_input_mouse_move(self.last_x, self.last_y, self.button_mask) };
            }
            InputEvent::MouseButton { button, pressed } => {
                let bit = match button {
                    MouseButton::Left => 1u32,
                    MouseButton::Right => 2u32,
                    MouseButton::Middle => 4u32,
                    _ => 0u32,
                };
                if *pressed {
                    self.button_mask |= bit;
                } else {
                    self.button_mask &= !bit;
                }
                let btn_idx = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => 0,
                };
                unsafe {
                    nodex_input_mouse_button(
                        self.last_x,
                        self.last_y,
                        btn_idx,
                        i32::from(*pressed),
                        1,
                    );
                }
            }
            InputEvent::MouseScroll { dx, dy } => {
                unsafe { nodex_input_scroll(*dx as f64, *dy as f64) };
            }
            InputEvent::Key {
                key,
                pressed,
                modifiers,
            } => {
                if let Some(vk) = keycode_to_macos_vk(*key) {
                    unsafe {
                        nodex_input_key(vk, i32::from(*pressed), modifiers.to_bits() as u32);
                    }
                }
            }
        }
        Ok(())
    }
}

fn keycode_to_macos_vk(key: KeyCode) -> Option<u16> {
    Some(match key {
        KeyCode::A => 0x00,
        KeyCode::S => 0x01,
        KeyCode::D => 0x02,
        KeyCode::F => 0x03,
        KeyCode::H => 0x04,
        KeyCode::G => 0x05,
        KeyCode::Z => 0x06,
        KeyCode::X => 0x07,
        KeyCode::C => 0x08,
        KeyCode::V => 0x09,
        KeyCode::B => 0x0B,
        KeyCode::Q => 0x0C,
        KeyCode::W => 0x0D,
        KeyCode::E => 0x0E,
        KeyCode::R => 0x0F,
        KeyCode::Y => 0x10,
        KeyCode::T => 0x11,
        KeyCode::Digit1 => 0x12,
        KeyCode::Digit2 => 0x13,
        KeyCode::Digit3 => 0x14,
        KeyCode::Digit4 => 0x15,
        KeyCode::Digit6 => 0x16,
        KeyCode::Digit5 => 0x17,
        KeyCode::Equal => 0x18,
        KeyCode::Digit9 => 0x19,
        KeyCode::Digit7 => 0x1A,
        KeyCode::Minus => 0x1B,
        KeyCode::Digit8 => 0x1C,
        KeyCode::Digit0 => 0x1D,
        KeyCode::BracketRight => 0x1E,
        KeyCode::O => 0x1F,
        KeyCode::U => 0x20,
        KeyCode::BracketLeft => 0x21,
        KeyCode::I => 0x22,
        KeyCode::P => 0x23,
        KeyCode::Enter => 0x24,
        KeyCode::L => 0x25,
        KeyCode::J => 0x26,
        KeyCode::Quote => 0x27,
        KeyCode::K => 0x28,
        KeyCode::Semicolon => 0x29,
        KeyCode::Backslash => 0x2A,
        KeyCode::Comma => 0x2B,
        KeyCode::Slash => 0x2C,
        KeyCode::N => 0x2D,
        KeyCode::M => 0x2E,
        KeyCode::Period => 0x2F,
        KeyCode::Tab => 0x30,
        KeyCode::Space => 0x31,
        KeyCode::Backquote => 0x32,
        KeyCode::Backspace => 0x33,
        KeyCode::Escape => 0x35,
        KeyCode::MetaRight => 0x36,
        KeyCode::MetaLeft => 0x37,
        KeyCode::ShiftLeft => 0x38,
        KeyCode::CapsLock => 0x39,
        KeyCode::AltLeft => 0x3A,
        KeyCode::ControlLeft => 0x3B,
        KeyCode::ShiftRight => 0x3C,
        KeyCode::AltRight => 0x3D,
        KeyCode::ControlRight => 0x3E,
        KeyCode::F1 => 0x7A,
        KeyCode::F2 => 0x78,
        KeyCode::F3 => 0x63,
        KeyCode::F4 => 0x76,
        KeyCode::F5 => 0x60,
        KeyCode::F6 => 0x61,
        KeyCode::F7 => 0x62,
        KeyCode::F8 => 0x64,
        KeyCode::F9 => 0x65,
        KeyCode::F10 => 0x6D,
        KeyCode::F11 => 0x67,
        KeyCode::F12 => 0x6F,
        KeyCode::Home => 0x73,
        KeyCode::PageUp => 0x74,
        KeyCode::Delete => 0x75,
        KeyCode::End => 0x77,
        KeyCode::PageDown => 0x79,
        KeyCode::ArrowLeft => 0x7B,
        KeyCode::ArrowRight => 0x7C,
        KeyCode::ArrowDown => 0x7D,
        KeyCode::ArrowUp => 0x7E,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_source::{VirtualInputState, VirtualTestSource};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    fn run_roundtrip(codec: VideoCodec) {
        let input_state = Arc::new(Mutex::new(VirtualInputState::default()));
        let mut source = VirtualTestSource::new(1280, 720, 60, input_state);
        let mut encoder = VtEncoder::new(1280, 720, codec, 60, 12_000, false).unwrap();
        let mut decoder = VtDecoder::new(codec).unwrap();

        let mut decoded_count = 0usize;
        let mut total_enc_us = 0u128;
        let mut total_dec_us = 0u128;
        let mut total_bytes = 0usize;

        for i in 0..10 {
            let frame = source.render_frame_now();
            let t0 = Instant::now();
            let pkt = encoder
                .encode(&frame, i == 0)
                .unwrap()
                .expect("encoder should emit packet");
            total_enc_us += t0.elapsed().as_micros();
            total_bytes += pkt.data.len();

            let t1 = Instant::now();
            if let Some(decoded) = decoder.decode(&pkt.data, pkt.pts_us).unwrap() {
                assert_eq!(decoded.width, 1280);
                assert_eq!(decoded.height, 720);
                assert_eq!(decoded.bgra.len(), 1280 * 720 * 4);
                // Ensure decoded frame isn't blank/solid
                let sample_diff = decoded.bgra[0]
                    .abs_diff(decoded.bgra[decoded.bgra.len() / 2])
                    .max(decoded.bgra[1].abs_diff(decoded.bgra[decoded.bgra.len() / 2 + 1]));
                assert!(sample_diff > 5, "decoded frame looks uniform/blank");
                total_dec_us += t1.elapsed().as_micros();
                decoded_count += 1;
            }
        }
        assert!(decoded_count >= 5, "expected at least 5 decoded frames, got {decoded_count}");
        println!(
            "[VideoToolbox {:?}] decoded={decoded_count}/10, avg_enc={:.2}ms, avg_dec={:.2}ms, avg_pkt={}B",
            codec,
            total_enc_us as f64 / 10_000.0,
            total_dec_us as f64 / (decoded_count as f64 * 1000.0),
            total_bytes / 10
        );
    }

    #[test]
    fn videotoolbox_h264_roundtrip() {
        run_roundtrip(VideoCodec::H264);
    }

    #[test]
    fn videotoolbox_hevc_roundtrip() {
        run_roundtrip(VideoCodec::Hevc);
    }

    #[test]
    fn videotoolbox_h264_to_openh264_decoder_roundtrip() {
        let input_state = Arc::new(Mutex::new(VirtualInputState::default()));
        let mut source = VirtualTestSource::new(1280, 720, 60, input_state);
        let mut encoder = VtEncoder::new(1280, 720, VideoCodec::H264, 60, 12_000, false).unwrap();
        let mut decoder = crate::software_h264::OpenH264Decoder::new().unwrap();

        let mut decoded_count = 0usize;
        for i in 0..10 {
            let frame = source.render_frame_now();
            let pkt = encoder
                .encode(&frame, i == 0)
                .unwrap()
                .expect("VideoToolbox H.264 encoder should emit packet");
            if let Some(decoded) = decoder.decode(&pkt.data, pkt.pts_us).unwrap() {
                assert_eq!(decoded.width, 1280);
                assert_eq!(decoded.height, 720);
                assert_eq!(decoded.bgra.len(), 1280 * 720 * 4);
                let sample_diff = decoded.bgra[0]
                    .abs_diff(decoded.bgra[decoded.bgra.len() / 2])
                    .max(decoded.bgra[1].abs_diff(decoded.bgra[decoded.bgra.len() / 2 + 1]));
                assert!(sample_diff > 5, "decoded frame looks uniform/blank");
                decoded_count += 1;
            }
        }
        assert!(
            decoded_count >= 8,
            "expected at least 8 VideoToolbox->OpenH264 decoded frames, got {decoded_count}"
        );
        println!("[VT H.264 -> OpenH264] decoded={decoded_count}/10");
    }
}
