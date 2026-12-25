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
