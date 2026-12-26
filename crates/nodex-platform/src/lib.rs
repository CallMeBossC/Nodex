pub mod clipboard;
pub mod software_h264;
pub mod test_source;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub mod linux;

use anyhow::Result;
use nodex_protocol::{DisplayDescriptor, InputEvent, VideoCodec};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayRect {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
}

impl DisplayRect {
    pub fn new(origin_x: i32, origin_y: i32, width: u32, height: u32) -> Self {
        Self {
            origin_x,
            origin_y,
            width: width.max(1),
            height: height.max(1),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed BGRA bytes (length == width * height * 4).
    pub bgra: Vec<u8>,
    pub pts_us: u64,
}

#[derive(Debug, Clone)]
pub struct EncodedPacket {
    pub codec: VideoCodec,
    pub is_keyframe: bool,
    pub pts_us: u64,
    /// Annex-B H.264 / HEVC byte stream.
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed BGRA bytes (length == width * height * 4).
    pub bgra: Vec<u8>,
    pub pts_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionStatus {
    pub screen_recording: bool,
    pub accessibility: bool,
    pub platform: String,
}

pub trait ScreenCapturer: Send {
    fn next_frame(&mut self, timeout_ms: u32) -> Result<Option<CapturedFrame>>;
}

pub trait VideoEncoder: Send {
    fn encode(
        &mut self,
        frame: &CapturedFrame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedPacket>>;
    fn set_bitrate(&mut self, bitrate_kbps: u32) -> Result<()>;
    fn codec(&self) -> VideoCodec;
}

pub trait VideoDecoder: Send {
    fn decode(&mut self, data: &[u8], pts_us: u64) -> Result<Option<DecodedFrame>>;
    fn codec(&self) -> VideoCodec;
}

pub trait InputInjector: Send {
    fn inject(&mut self, event: &InputEvent, display_rect: DisplayRect) -> Result<()>;
}

pub fn supported_codecs() -> Vec<VideoCodec> {
    #[cfg(target_os = "macos")]
    {
        return vec![VideoCodec::Hevc, VideoCodec::H264];
    }
    #[cfg(not(target_os = "macos"))]
    {
        vec![VideoCodec::H264]
    }
}

pub fn check_permissions() -> PermissionStatus {
    #[cfg(target_os = "macos")]
    {
        return macos::check_permissions();
    }
    #[cfg(not(target_os = "macos"))]
    {
        PermissionStatus {
            screen_recording: true,
            accessibility: true,
            platform: std::env::consts::OS.to_string(),
        }
    }
}

pub fn open_permission_settings(kind: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        return macos::open_permission_settings(kind);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockOutcome {
    AlreadyUnlocked,
    Unlocked,
    Unsupported(String),
    Failed(String),
}

pub fn is_screen_locked() -> bool {
    #[cfg(target_os = "macos")]
    {
        return macos::is_screen_locked();
    }
    #[cfg(target_os = "windows")]
    {
        return windows::is_screen_locked();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::is_screen_locked();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

pub fn unlock_screen(password: &str) -> UnlockOutcome {
    #[cfg(target_os = "macos")]
    {
        return macos::unlock_screen(password);
    }
    #[cfg(target_os = "windows")]
    {
        return windows::unlock_screen(password);
    }
    #[cfg(target_os = "linux")]
    {
        return linux::unlock_screen(password);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = password;
        UnlockOutcome::Unsupported("当前平台暂不支持远程自动开锁".to_string())
    }
}

/// Maps a printable US-ASCII character (0x20..=0x7E) to `(KeyCode, needs_shift)`.
pub fn ascii_char_to_key(ch: char) -> Option<(nodex_protocol::KeyCode, bool)> {
    use nodex_protocol::KeyCode;
    Some(match ch {
        'a' => (KeyCode::A, false),
        'b' => (KeyCode::B, false),
        'c' => (KeyCode::C, false),
        'd' => (KeyCode::D, false),
        'e' => (KeyCode::E, false),
        'f' => (KeyCode::F, false),
        'g' => (KeyCode::G, false),
        'h' => (KeyCode::H, false),
        'i' => (KeyCode::I, false),
        'j' => (KeyCode::J, false),
        'k' => (KeyCode::K, false),
        'l' => (KeyCode::L, false),
        'm' => (KeyCode::M, false),
        'n' => (KeyCode::N, false),
        'o' => (KeyCode::O, false),
        'p' => (KeyCode::P, false),
        'q' => (KeyCode::Q, false),
        'r' => (KeyCode::R, false),
        's' => (KeyCode::S, false),
        't' => (KeyCode::T, false),
        'u' => (KeyCode::U, false),
        'v' => (KeyCode::V, false),
        'w' => (KeyCode::W, false),
        'x' => (KeyCode::X, false),
        'y' => (KeyCode::Y, false),
        'z' => (KeyCode::Z, false),
        'A' => (KeyCode::A, true),
        'B' => (KeyCode::B, true),
        'C' => (KeyCode::C, true),
        'D' => (KeyCode::D, true),
        'E' => (KeyCode::E, true),
        'F' => (KeyCode::F, true),
        'G' => (KeyCode::G, true),
        'H' => (KeyCode::H, true),
        'I' => (KeyCode::I, true),
        'J' => (KeyCode::J, true),
        'K' => (KeyCode::K, true),
        'L' => (KeyCode::L, true),
        'M' => (KeyCode::M, true),
        'N' => (KeyCode::N, true),
        'O' => (KeyCode::O, true),
        'P' => (KeyCode::P, true),
        'Q' => (KeyCode::Q, true),
        'R' => (KeyCode::R, true),
        'S' => (KeyCode::S, true),
        'T' => (KeyCode::T, true),
        'U' => (KeyCode::U, true),
        'V' => (KeyCode::V, true),
        'W' => (KeyCode::W, true),
        'X' => (KeyCode::X, true),
        'Y' => (KeyCode::Y, true),
        'Z' => (KeyCode::Z, true),
        '0' => (KeyCode::Digit0, false),
        '1' => (KeyCode::Digit1, false),
        '2' => (KeyCode::Digit2, false),
        '3' => (KeyCode::Digit3, false),
        '4' => (KeyCode::Digit4, false),
        '5' => (KeyCode::Digit5, false),
        '6' => (KeyCode::Digit6, false),
        '7' => (KeyCode::Digit7, false),
        '8' => (KeyCode::Digit8, false),
        '9' => (KeyCode::Digit9, false),
        ')' => (KeyCode::Digit0, true),
        '!' => (KeyCode::Digit1, true),
        '@' => (KeyCode::Digit2, true),
        '#' => (KeyCode::Digit3, true),
        '$' => (KeyCode::Digit4, true),
        '%' => (KeyCode::Digit5, true),
        '^' => (KeyCode::Digit6, true),
        '&' => (KeyCode::Digit7, true),
        '*' => (KeyCode::Digit8, true),
        '(' => (KeyCode::Digit9, true),
        ' ' => (KeyCode::Space, false),
        '-' => (KeyCode::Minus, false),
        '_' => (KeyCode::Minus, true),
        '=' => (KeyCode::Equal, false),
        '+' => (KeyCode::Equal, true),
        '[' => (KeyCode::BracketLeft, false),
        '{' => (KeyCode::BracketLeft, true),
        ']' => (KeyCode::BracketRight, false),
        '}' => (KeyCode::BracketRight, true),
        '\\' => (KeyCode::Backslash, false),
        '|' => (KeyCode::Backslash, true),
        ';' => (KeyCode::Semicolon, false),
        ':' => (KeyCode::Semicolon, true),
        '\'' => (KeyCode::Quote, false),
        '"' => (KeyCode::Quote, true),
        '`' => (KeyCode::Backquote, false),
        '~' => (KeyCode::Backquote, true),
        ',' => (KeyCode::Comma, false),
        '<' => (KeyCode::Comma, true),
        '.' => (KeyCode::Period, false),
        '>' => (KeyCode::Period, true),
        '/' => (KeyCode::Slash, false),
        '?' => (KeyCode::Slash, true),
        _ => return None,
    })
}

pub fn lock_screen() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        return macos::lock_screen();
    }
    #[cfg(target_os = "windows")]
    {
        return windows::lock_screen();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::lock_screen();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Ok(())
    }
}

pub fn wake_display() {
    #[cfg(target_os = "macos")]
    {
        macos::wake_display();
    }
}

pub fn has_physical_display() -> bool {
    #[cfg(target_os = "macos")]
    {
        return macos::has_physical_display();
    }
    #[cfg(not(target_os = "macos"))]
    {
        !list_displays().is_empty()
    }
}

pub fn ensure_virtual_display(width: u32, height: u32, fps: u32) -> Result<u32> {
    #[cfg(target_os = "macos")]
    {
        return macos::ensure_virtual_display(width, height, fps);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (width, height, fps);
        Err(anyhow::anyhow!("virtual display is only supported on macOS"))
    }
}

pub fn destroy_virtual_display() {
    #[cfg(target_os = "macos")]
    {
        macos::destroy_virtual_display();
    }
}

pub fn virtual_display_id() -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        return macos::virtual_display_id();
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub fn clipboard_change_count() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        return macos::clipboard_change_count();
    }
    #[cfg(target_os = "windows")]
    {
        return windows::clipboard_change_count();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

pub fn list_displays() -> Vec<DisplayDescriptor> {
    #[cfg(target_os = "macos")]
    {
        return macos::list_displays();
    }
    #[cfg(target_os = "windows")]
    {
        return windows::list_displays();
    }
    #[cfg(target_os = "linux")]
    {
        return linux::list_displays();
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        vec![test_source::virtual_display_descriptor(1280, 720)]
    }
}

pub fn create_encoder(
    width: u32,
    height: u32,
    codec: VideoCodec,
    fps: u32,
    bitrate_kbps: u32,
    chroma_444: bool,
) -> Result<Box<dyn VideoEncoder>> {
    #[cfg(target_os = "macos")]
    {
        match macos::VtEncoder::new(width, height, codec, fps, bitrate_kbps, chroma_444) {
            Ok(enc) => return Ok(Box::new(enc)),
            Err(e) if codec == VideoCodec::H264 => {
                let _ = e;
                return Ok(Box::new(software_h264::OpenH264Encoder::new(
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                )?));
            }
            Err(e) => return Err(e),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = chroma_444;
        if codec != VideoCodec::H264 {
            return Err(anyhow::anyhow!(
                "codec {:?} not supported on this platform yet; use H.264",
                codec
            ));
        }
        Ok(Box::new(software_h264::OpenH264Encoder::new(
            width,
            height,
            fps,
            bitrate_kbps,
        )?))
    }
}

pub fn create_decoder(codec: VideoCodec) -> Result<Box<dyn VideoDecoder>> {
    #[cfg(target_os = "macos")]
    {
        match macos::VtDecoder::new(codec) {
            Ok(dec) => return Ok(Box::new(dec)),
            Err(e) if codec == VideoCodec::H264 => {
                let _ = e;
                return Ok(Box::new(software_h264::OpenH264Decoder::new()?));
            }
            Err(e) => return Err(e),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        if codec != VideoCodec::H264 {
            return Err(anyhow::anyhow!(
                "codec {:?} decoder not supported on this platform yet; use H.264",
                codec
            ));
        }
        Ok(Box::new(software_h264::OpenH264Decoder::new()?))
    }
}

pub fn create_screen_capturer(
    display_id: u32,
    width: u32,
    height: u32,
    fps: u32,
    show_cursor: bool,
) -> Result<Box<dyn ScreenCapturer>> {
    #[cfg(target_os = "macos")]
    {
        let cap = macos::MacScreenCapturer::start(display_id, width, height, fps, show_cursor)?;
        return Ok(Box::new(cap));
    }
    #[cfg(target_os = "windows")]
    {
        let cap = windows::WinScreenCapturer::start(display_id, width, height, fps, show_cursor)?;
        return Ok(Box::new(cap));
    }
    #[cfg(target_os = "linux")]
    {
        let cap = linux::LinuxX11Capturer::start(display_id, width, height, fps, show_cursor)?;
        return Ok(Box::new(cap));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (display_id, width, height, fps, show_cursor);
        Err(anyhow::anyhow!("screen capturer not implemented on this OS"))
    }
}

pub fn create_input_injector() -> Box<dyn InputInjector> {
    #[cfg(target_os = "macos")]
    {
        return Box::new(macos::MacInputInjector::new());
    }
    #[cfg(target_os = "windows")]
    {
        return Box::new(windows::WinInputInjector::new());
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(inj) = linux::LinuxX11InputInjector::new() {
            return Box::new(inj);
        }
        return Box::new(test_source::NoopInputInjector);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Box::new(test_source::NoopInputInjector)
    }
}

#[cfg(test)]
mod tests {
    use super::ascii_char_to_key;

    #[test]
    fn ascii_char_to_key_covers_all_95_printable_ascii() {
        let mut count = 0usize;
        for byte in 0x20u8..=0x7Eu8 {
            let ch = byte as char;
            assert!(
                ascii_char_to_key(ch).is_some(),
                "missing mapping for ASCII char {ch:?} (0x{byte:02x})"
            );
            count += 1;
        }
        assert_eq!(count, 95);
        assert!(ascii_char_to_key('\n').is_none());
        assert!(ascii_char_to_key('中').is_none());
    }
}
