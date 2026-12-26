pub mod fec;
pub mod input;
pub mod messages;
pub mod video;

pub const PROTOCOL_VERSION: u32 = 2;
pub const ALPN_PROTOCOL: &[u8] = b"nodex/1";
pub const DEFAULT_PORT: u16 = 45880;
pub const MAX_CONTROL_FRAME_BYTES: usize = 16 * 1024 * 1024;
pub const DEFAULT_MAX_DATAGRAM_BYTES: usize = 1380;
pub const DEFAULT_FEC_GROUP_SIZE: u8 = 8;

pub use fec::{decode_missing_shard, generate_parity_shard};
pub use input::{InputEvent, KeyCode, Modifiers, MouseButton};
pub use messages::{
    AuthChallengeMode, AuthMessage, AuthSecretKind, ClipboardMessage, ControlMessage,
    DisplayDescriptor, FileTransferAck, FileTransferHeader, StreamConfig, StreamKind,
    TerminalMessage, UnlockRequest, UnlockResponse, VideoCodec,
};
pub use video::{
    packetize_frame, FrameReassembler, ReassembledFrame, VideoPacketHeader,
    VIDEO_FLAG_CHROMA_444, VIDEO_FLAG_KEYFRAME, VIDEO_HEADER_LEN, VIDEO_MAGIC_DATA,
    VIDEO_MAGIC_PARITY,
};
