use serde::{Deserialize, Serialize};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StreamKind {
    Control = 1,
    Input = 2,
    Clipboard = 3,
    FileTransfer = 4,
    Ping = 5,
    Terminal = 6,
    Unlock = 7,
}

impl TryFrom<u8> for StreamKind {
    type Error = ();

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(StreamKind::Control),
            2 => Ok(StreamKind::Input),
            3 => Ok(StreamKind::Clipboard),
            4 => Ok(StreamKind::FileTransfer),
            5 => Ok(StreamKind::Ping),
            6 => Ok(StreamKind::Terminal),
            7 => Ok(StreamKind::Unlock),
            _ => Err(()),
        }
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoCodec {
    H264 = 1,
    Hevc = 2,
}

impl VideoCodec {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(VideoCodec::H264),
            2 => Some(VideoCodec::Hevc),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264",
            VideoCodec::Hevc => "HEVC",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayDescriptor {
    pub id: u32,
    pub name: String,
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: u32,
    pub height: u32,
    pub logical_width: u32,
    pub logical_height: u32,
    pub is_primary: bool,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthChallengeMode {
    Trusted,
    PairingRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthSecretKind {
    PairingCode,
    UnattendedPassword,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AuthMessage {
    Hello {
        client_device_id: String,
        client_name: String,
        protocol_version: u32,
    },
    AuthChallenge {
        mode: AuthChallengeMode,
        server_device_id: String,
        server_name: String,
        server_os: String,
        capture_source: String,
        supported_codecs: Vec<VideoCodec>,
        has_unattended_password: bool,
        displays: Vec<DisplayDescriptor>,
    },
    Spake2Msg {
        kind: AuthSecretKind,
        payload: Vec<u8>,
    },
    Spake2Confirm([u8; 32]),
    AuthResult {
        ok: bool,
        reason: Option<String>,
        trusted: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StreamConfig {
    pub codec: VideoCodec,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub chroma_444: bool,
    pub display_id: u32,
    pub show_cursor: bool,
    pub max_width: u32,
    pub max_height: u32,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            codec: VideoCodec::Hevc,
            fps: 60,
            bitrate_kbps: 20_000,
            chroma_444: false,
            display_id: 0,
            show_cursor: false,
            max_width: 1920,
            max_height: 1080,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlMessage {
    StartStream(StreamConfig),
    UpdateStream(StreamConfig),
    RequestKeyFrame { reason: String },
    SelectDisplay { display_id: u32 },
    LockRemoteScreen,
    HostTelemetry {
        encode_us: u32,
        capture_fps: f32,
        active_codec: VideoCodec,
        width: u32,
        height: u32,
        capture_source: String,
    },
    Ping { seq: u64, sent_us: u64 },
    Pong { seq: u64, sent_us: u64 },
    Disconnect,
    CaptureError { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ClipboardMessage {
    Text(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileTransferHeader {
    pub file_name: String,
    pub file_size: u64,
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileTransferAck {
    pub ok: bool,
    pub saved_path: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TerminalMessage {
    Open { cols: u16, rows: u16 },
    Input(Vec<u8>),
    Output(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Closed { exit_code: Option<i32> },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnlockRequest {
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UnlockResponse {
    pub ok: bool,
    pub was_locked: bool,
    pub message: String,
}
