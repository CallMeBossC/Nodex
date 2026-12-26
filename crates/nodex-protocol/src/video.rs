use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

use bytes::{Buf, BufMut, Bytes, BytesMut};
use thiserror::Error;

use crate::fec::{decode_missing_shard, generate_parity_shard};
use crate::messages::VideoCodec;

pub const VIDEO_MAGIC_DATA: u8 = b'N';
pub const VIDEO_MAGIC_PARITY: u8 = b'F';
pub const VIDEO_FLAG_KEYFRAME: u8 = 1 << 0;
pub const VIDEO_FLAG_CHROMA_444: u8 = 1 << 1;
pub const VIDEO_HEADER_LEN: usize = 24;

#[derive(Debug, Error)]
pub enum VideoPacketError {
    #[error("packet too short: {0} bytes")]
    TooShort(usize),
    #[error("invalid video packet magic: {0}")]
    InvalidMagic(u8),
    #[error("invalid codec id: {0}")]
    InvalidCodec(u8),
    #[error("payload length mismatch: header={expected}, actual={actual}")]
    LengthMismatch { expected: usize, actual: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoPacketHeader {
    pub is_parity: bool,
    pub codec: VideoCodec,
    pub flags: u8,
    pub group_size: u8,
    pub frame_id: u32,
    pub pts_us: u64,
    pub shard_idx: u16,
    pub total_data_shards: u16,
    pub total_parity_shards: u16,
    pub payload_len: u16,
}

impl VideoPacketHeader {
    pub fn is_keyframe(&self) -> bool {
        self.flags & VIDEO_FLAG_KEYFRAME != 0
    }

    pub fn is_chroma_444(&self) -> bool {
        self.flags & VIDEO_FLAG_CHROMA_444 != 0
    }

    pub fn encode(&self, out: &mut BytesMut) {
        let magic = if self.is_parity {
            VIDEO_MAGIC_PARITY
        } else {
            VIDEO_MAGIC_DATA
        };
        out.put_u8(magic);
        out.put_u8(self.codec.as_u8());
        out.put_u8(self.flags);
        out.put_u8(self.group_size);
        out.put_u32(self.frame_id);
        out.put_u64(self.pts_us);
        out.put_u16(self.shard_idx);
        out.put_u16(self.total_data_shards);
        out.put_u16(self.total_parity_shards);
        out.put_u16(self.payload_len);
    }

    pub fn decode(mut buf: &[u8]) -> Result<(Self, &[u8]), VideoPacketError> {
        if buf.len() < VIDEO_HEADER_LEN {
            return Err(VideoPacketError::TooShort(buf.len()));
        }
        let magic = buf.get_u8();
        let is_parity = match magic {
            VIDEO_MAGIC_DATA => false,
            VIDEO_MAGIC_PARITY => true,
            other => return Err(VideoPacketError::InvalidMagic(other)),
        };
        let codec_raw = buf.get_u8();
        let codec = VideoCodec::from_u8(codec_raw)
            .ok_or(VideoPacketError::InvalidCodec(codec_raw))?;
        let flags = buf.get_u8();
        let group_size = buf.get_u8().max(1);
        let frame_id = buf.get_u32();
        let pts_us = buf.get_u64();
        let shard_idx = buf.get_u16();
        let total_data_shards = buf.get_u16();
        let total_parity_shards = buf.get_u16();
        let payload_len = buf.get_u16();

        if !is_parity && buf.len() != payload_len as usize {
            return Err(VideoPacketError::LengthMismatch {
                expected: payload_len as usize,
                actual: buf.len(),
            });
        }

        Ok((
            Self {
                is_parity,
                codec,
                flags,
                group_size,
                frame_id,
                pts_us,
                shard_idx,
                total_data_shards,
                total_parity_shards,
                payload_len,
            },
            buf,
        ))
    }
}

/// Splits an encoded Annex-B frame into QUIC datagram shards and appends 1 XOR parity shard
/// per `fec_group_size` data shards.
#[allow(clippy::too_many_arguments)]
pub fn packetize_frame(
    frame_id: u32,
    pts_us: u64,
    codec: VideoCodec,
    is_keyframe: bool,
    chroma_444: bool,
    data: &[u8],
    max_datagram_size: usize,
    fec_group_size: u8,
) -> Vec<Bytes> {
    let max_payload = max_datagram_size
        .saturating_sub(VIDEO_HEADER_LEN)
        .clamp(64, u16::MAX as usize);
    let group_size = fec_group_size.max(1) as usize;
    let flags = (if is_keyframe { VIDEO_FLAG_KEYFRAME } else { 0 })
        | (if chroma_444 { VIDEO_FLAG_CHROMA_444 } else { 0 });

    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![&[]]
    } else {
        data.chunks(max_payload).collect()
    };
    let total_data = chunks.len();
    let total_parity = if fec_group_size == 0 {
        0
    } else {
        (total_data + group_size - 1) / group_size
    };

    let mut packets = Vec::with_capacity(total_data + total_parity);

    for (idx, chunk) in chunks.iter().enumerate() {
        let header = VideoPacketHeader {
            is_parity: false,
            codec,
            flags,
            group_size: fec_group_size.max(1),
            frame_id,
            pts_us,
            shard_idx: idx as u16,
            total_data_shards: total_data as u16,
            total_parity_shards: total_parity as u16,
            payload_len: chunk.len() as u16,
        };
        let mut pkt = BytesMut::with_capacity(VIDEO_HEADER_LEN + chunk.len());
        header.encode(&mut pkt);
        pkt.extend_from_slice(chunk);
        packets.push(pkt.freeze());
    }

    if fec_group_size > 0 {
        for g in 0..total_parity {
            let start = g * group_size;
            let end = (start + group_size).min(total_data);
            let group_shards: Vec<(u16, &[u8])> = chunks[start..end]
                .iter()
                .map(|c| (c.len() as u16, *c))
                .collect();
            let (len_xor, parity_bytes) = generate_parity_shard(&group_shards);
            let header = VideoPacketHeader {
                is_parity: true,
                codec,
                flags,
                group_size: fec_group_size.max(1),
                frame_id,
                pts_us,
                shard_idx: g as u16,
                total_data_shards: total_data as u16,
                total_parity_shards: total_parity as u16,
                payload_len: len_xor,
            };
            let mut pkt = BytesMut::with_capacity(VIDEO_HEADER_LEN + parity_bytes.len());
            header.encode(&mut pkt);
            pkt.extend_from_slice(&parity_bytes);
            packets.push(pkt.freeze());
        }
    }

    packets
}

#[derive(Debug, Clone)]
pub struct ReassembledFrame {
    pub frame_id: u32,
    pub pts_us: u64,
    pub codec: VideoCodec,
    pub is_keyframe: bool,
    pub chroma_444: bool,
    pub data: Vec<u8>,
    pub fec_recovered: usize,
}

struct InFlightFrame {
    codec: VideoCodec,
    flags: u8,
    group_size: usize,
    pts_us: u64,
    total_data: usize,
    data_shards: HashMap<usize, Vec<u8>>,
    parity_shards: HashMap<usize, (u16, Vec<u8>)>,
    first_seen: Instant,
    fec_recovered: usize,
}

impl InFlightFrame {
    fn try_recover_group(&mut self, group_idx: usize) {
        let Some((parity_len_xor, parity_bytes)) = self.parity_shards.get(&group_idx) else {
            return;
        };
        let start = group_idx * self.group_size;
        let end = (start + self.group_size).min(self.total_data);
        let mut missing = Vec::new();
        for idx in start..end {
            if !self.data_shards.contains_key(&idx) {
                missing.push(idx);
            }
        }
        if missing.len() == 1 {
            let miss_idx = missing[0];
            let present: Vec<(u16, &[u8])> = (start..end)
                .filter(|&i| i != miss_idx)
                .filter_map(|i| self.data_shards.get(&i).map(|v| (v.len() as u16, v.as_slice())))
                .collect();
            let recovered = decode_missing_shard(*parity_len_xor, parity_bytes, &present);
            self.data_shards.insert(miss_idx, recovered);
            self.fec_recovered += 1;
        }
    }

    fn is_complete(&self) -> bool {
        self.data_shards.len() == self.total_data
    }

    fn assemble(mut self, frame_id: u32) -> ReassembledFrame {
        let mut total_len = 0usize;
        for i in 0..self.total_data {
            if let Some(s) = self.data_shards.get(&i) {
                total_len += s.len();
            }
        }
        let mut data = Vec::with_capacity(total_len);
        for i in 0..self.total_data {
            if let Some(s) = self.data_shards.remove(&i) {
                data.extend_from_slice(&s);
            }
        }
        ReassembledFrame {
            frame_id,
            pts_us: self.pts_us,
            codec: self.codec,
            is_keyframe: self.flags & VIDEO_FLAG_KEYFRAME != 0,
            chroma_444: self.flags & VIDEO_FLAG_CHROMA_444 != 0,
            data,
            fec_recovered: self.fec_recovered,
        }
    }
}

pub struct FrameReassembler {
    frames: BTreeMap<u32, InFlightFrame>,
    last_emitted: Option<u32>,
    max_in_flight: usize,
    frame_timeout: Duration,
    accounted_dropped_ids: BTreeSet<u32>,
    pub total_fec_recovered: u64,
    pub total_dropped_frames: u64,
    pub total_expected_packets: u64,
    pub total_lost_packets: u64,
    pub needs_keyframe: bool,
}

impl Default for FrameReassembler {
    fn default() -> Self {
        Self::new(16, Duration::from_millis(60))
    }
}

impl FrameReassembler {
    pub fn new(max_in_flight: usize, frame_timeout: Duration) -> Self {
        Self {
            frames: BTreeMap::new(),
            last_emitted: None,
            max_in_flight,
            frame_timeout,
            accounted_dropped_ids: BTreeSet::new(),
            total_fec_recovered: 0,
            total_dropped_frames: 0,
            total_expected_packets: 0,
            total_lost_packets: 0,
            needs_keyframe: false,
        }
    }

    fn account_dropped_frame(&mut self, frame_id: u32, frame: &InFlightFrame) {
        let received_raw = frame.data_shards.len().saturating_sub(frame.fec_recovered);
        self.total_expected_packets = self
            .total_expected_packets
            .saturating_add(frame.total_data as u64);
        self.total_lost_packets = self
            .total_lost_packets
            .saturating_add(frame.total_data.saturating_sub(received_raw) as u64);
        self.accounted_dropped_ids.insert(frame_id);
    }

    /// Consumes a raw QUIC datagram packet and returns a completed frame if ready.
    pub fn push_datagram(&mut self, datagram: &[u8]) -> Result<Option<ReassembledFrame>, VideoPacketError> {
        let (header, payload) = VideoPacketHeader::decode(datagram)?;

        // Ignore stale frames that are older than or equal to the last emitted frame.
        if let Some(last) = self.last_emitted {
            if header.frame_id <= last {
                return Ok(None);
            }
        }

        // Handle sender restart (large backward jump in frame_id).
        if let Some(last) = self.last_emitted {
            if last.saturating_sub(header.frame_id) > 10_000 {
                self.frames.clear();
                self.accounted_dropped_ids.clear();
                self.last_emitted = None;
            }
        }

        let entry = self.frames.entry(header.frame_id).or_insert_with(|| InFlightFrame {
            codec: header.codec,
            flags: header.flags,
            group_size: header.group_size.max(1) as usize,
            pts_us: header.pts_us,
            total_data: header.total_data_shards as usize,
            data_shards: HashMap::new(),
            parity_shards: HashMap::new(),
            first_seen: Instant::now(),
            fec_recovered: 0,
        });

        let group_size = entry.group_size;
        if header.is_parity {
            let group_idx = header.shard_idx as usize;
            entry
                .parity_shards
                .entry(group_idx)
                .or_insert_with(|| (header.payload_len, payload.to_vec()));
            entry.try_recover_group(group_idx);
        } else {
            let shard_idx = header.shard_idx as usize;
            if shard_idx < entry.total_data {
                entry
                    .data_shards
                    .entry(shard_idx)
                    .or_insert_with(|| payload.to_vec());
                let group_idx = shard_idx / group_size;
                entry.try_recover_group(group_idx);
            }
        }

        // Prune expired / overflow frames.
        self.evict_expired();

        if let Some(in_flight) = self.frames.get(&header.frame_id) {
            if in_flight.is_complete() {
                let frame = self.frames.remove(&header.frame_id).unwrap();
                // Drop older incomplete frames so latency stays minimal.
                let dropped_older: Vec<u32> = self
                    .frames
                    .keys()
                    .copied()
                    .filter(|&id| id < header.frame_id)
                    .collect();
                if !dropped_older.is_empty() {
                    self.total_dropped_frames += dropped_older.len() as u64;
                    for id in dropped_older {
                        if let Some(dropped) = self.frames.remove(&id) {
                            self.account_dropped_frame(id, &dropped);
                        }
                    }
                    self.needs_keyframe = true;
                }
                let is_keyframe = frame.flags & VIDEO_FLAG_KEYFRAME != 0;
                if let Some(prev) = self.last_emitted {
                    if header.frame_id > prev + 1 && header.frame_id - prev < 1_000 {
                        let gap_total = (header.frame_id - prev - 1) as usize;
                        let already_accounted = self
                            .accounted_dropped_ids
                            .range((prev + 1)..header.frame_id)
                            .count();
                        let unseen = gap_total.saturating_sub(already_accounted) as u64;
                        if unseen > 0 {
                            self.total_dropped_frames =
                                self.total_dropped_frames.saturating_add(unseen);
                            self.total_expected_packets =
                                self.total_expected_packets.saturating_add(unseen);
                            self.total_lost_packets =
                                self.total_lost_packets.saturating_add(unseen);
                            if !is_keyframe {
                                self.needs_keyframe = true;
                            }
                        }
                    }
                }
                self.accounted_dropped_ids.retain(|&id| id > header.frame_id);
                self.total_expected_packets = self
                    .total_expected_packets
                    .saturating_add(frame.total_data as u64);
                self.total_lost_packets = self
                    .total_lost_packets
                    .saturating_add(frame.fec_recovered as u64);
                self.total_fec_recovered += frame.fec_recovered as u64;
                self.last_emitted = Some(header.frame_id);
                if is_keyframe {
                    self.needs_keyframe = false;
                }
                return Ok(Some(frame.assemble(header.frame_id)));
            }
        }

        Ok(None)
    }

    pub fn evict_expired(&mut self) {
        let now = Instant::now();
        let expired: Vec<u32> = self
            .frames
            .iter()
            .filter(|(_, f)| now.duration_since(f.first_seen) > self.frame_timeout)
            .map(|(&id, _)| id)
            .collect();
        if !expired.is_empty() {
            for id in expired {
                if let Some(dropped) = self.frames.remove(&id) {
                    self.account_dropped_frame(id, &dropped);
                    self.total_dropped_frames += 1;
                }
            }
            self.needs_keyframe = true;
        }
        while self.frames.len() > self.max_in_flight {
            if let Some(oldest) = self.frames.keys().next().copied() {
                if let Some(dropped) = self.frames.remove(&oldest) {
                    self.account_dropped_frame(oldest, &dropped);
                    self.total_dropped_frames += 1;
                    self.needs_keyframe = true;
                }
            }
        }
    }

    pub fn take_needs_keyframe(&mut self) -> bool {
        let v = self.needs_keyframe;
        self.needs_keyframe = false;
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{ControlMessage, StreamConfig};

    #[test]
    fn control_message_roundtrip() {
        let msg = ControlMessage::StartStream(StreamConfig {
            codec: VideoCodec::Hevc,
            fps: 120,
            bitrate_kbps: 40_000,
            chroma_444: true,
            display_id: 2,
            show_cursor: true,
            max_width: 2560,
            max_height: 1440,
        });
        let encoded = bincode::serialize(&msg).unwrap();
        let decoded: ControlMessage = bincode::deserialize(&encoded).unwrap();
        match decoded {
            ControlMessage::StartStream(cfg) => {
                assert_eq!(cfg.codec, VideoCodec::Hevc);
                assert_eq!(cfg.fps, 120);
                assert!(cfg.chroma_444);
                assert_eq!(cfg.display_id, 2);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn stream_config_defaults_to_hiding_remote_cursor() {
        assert!(!StreamConfig::default().show_cursor);
    }

    #[test]
    fn control_message_capture_error_roundtrip() {
        let msg = ControlMessage::CaptureError {
            message: "缺少屏幕录制权限 (SCStreamError -3801)".to_string(),
        };
        let encoded = bincode::serialize(&msg).unwrap();
        let decoded: ControlMessage = bincode::deserialize(&encoded).unwrap();
        match decoded {
            ControlMessage::CaptureError { message } => {
                assert_eq!(message, "缺少屏幕录制权限 (SCStreamError -3801)");
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn packetize_and_reassemble_exact() {
        let payload: Vec<u8> = (0..12_345u32).map(|i| (i * 31 % 251) as u8).collect();
        let pkts = packetize_frame(7, 123_456, VideoCodec::Hevc, true, false, &payload, 1200, 8);
        let mut reassembler = FrameReassembler::default();
        let mut result = None;
        for p in &pkts {
            if let Some(frame) = reassembler.push_datagram(p).unwrap() {
                result = Some(frame);
            }
        }
        let frame = result.expect("frame should complete");
        assert_eq!(frame.frame_id, 7);
        assert_eq!(frame.pts_us, 123_456);
        assert!(frame.is_keyframe);
        assert_eq!(frame.data, payload);
        assert_eq!(frame.fec_recovered, 0);
    }

    #[test]
    fn fec_recovers_dropped_last_uneven_shard() {
        let payload: Vec<u8> = (0..11_111u32).map(|i| (i * 17 % 256) as u8).collect();
        let pkts = packetize_frame(1, 5000, VideoCodec::H264, true, true, &payload, 1200, 8);
        let (hdr0, _) = VideoPacketHeader::decode(&pkts[0]).unwrap();
        let last_data_idx = (hdr0.total_data_shards - 1) as usize;

        let mut reassembler = FrameReassembler::default();
        let mut result = None;
        for (i, p) in pkts.iter().enumerate() {
            if i == last_data_idx {
                continue; // Drop the short final shard!
            }
            if let Some(frame) = reassembler.push_datagram(p).unwrap() {
                result = Some(frame);
            }
        }
        let frame = result.expect("FEC must recover missing uneven final shard");
        assert_eq!(frame.data, payload);
        assert_eq!(frame.fec_recovered, 1);
        assert!(frame.chroma_444);
    }

    #[test]
    fn fec_recovers_one_drop_per_group() {
        let payload: Vec<u8> = (0..25_000u32).map(|i| (i * 13 % 253) as u8).collect();
        let pkts = packetize_frame(42, 99999, VideoCodec::Hevc, false, false, &payload, 1200, 8);
        let mut reassembler = FrameReassembler::default();
        let mut result = None;
        for (i, p) in pkts.iter().enumerate() {
            // Drop shard 2 (group 0) and shard 10 (group 1)
            if i == 2 || i == 10 {
                continue;
            }
            if let Some(frame) = reassembler.push_datagram(p).unwrap() {
                result = Some(frame);
            }
        }
        let frame = result.expect("FEC must recover one dropped shard per group");
        assert_eq!(frame.data, payload);
        assert_eq!(frame.fec_recovered, 2);
    }

    #[test]
    fn packet_loss_counters_zero_when_all_shards_arrive() {
        let payload: Vec<u8> = (0..12_345u32).map(|i| (i * 31 % 251) as u8).collect();
        let pkts = packetize_frame(1, 1000, VideoCodec::H264, true, false, &payload, 1200, 8);
        let (hdr0, _) = VideoPacketHeader::decode(&pkts[0]).unwrap();
        let mut reassembler = FrameReassembler::default();
        let mut emitted = false;
        for p in &pkts {
            if reassembler.push_datagram(p).unwrap().is_some() {
                emitted = true;
            }
        }
        assert!(emitted);
        assert_eq!(reassembler.total_expected_packets, hdr0.total_data_shards as u64);
        assert_eq!(reassembler.total_lost_packets, 0);
        assert_eq!(reassembler.total_dropped_frames, 0);
    }

    #[test]
    fn packet_loss_counters_count_fec_recovered_shards() {
        let payload: Vec<u8> = (0..25_000u32).map(|i| (i * 13 % 253) as u8).collect();
        let pkts = packetize_frame(1, 2000, VideoCodec::Hevc, false, false, &payload, 1200, 8);
        let (hdr0, _) = VideoPacketHeader::decode(&pkts[0]).unwrap();
        let mut reassembler = FrameReassembler::default();
        let mut emitted = false;
        for (i, p) in pkts.iter().enumerate() {
            if i == 2 || i == 10 {
                continue;
            }
            if reassembler.push_datagram(p).unwrap().is_some() {
                emitted = true;
            }
        }
        assert!(emitted);
        assert_eq!(reassembler.total_expected_packets, hdr0.total_data_shards as u64);
        assert_eq!(reassembler.total_lost_packets, 2);
        assert_eq!(reassembler.total_fec_recovered, 2);
    }

    #[test]
    fn packet_loss_counters_account_dropped_partial_and_unseen_frames_without_double_counting() {
        let payload: Vec<u8> = (0..6_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let pkts_f1 = packetize_frame(1, 1000, VideoCodec::H264, true, false, &payload, 1200, 0);
        let pkts_f2 = packetize_frame(2, 2000, VideoCodec::H264, false, false, &payload, 1200, 0);
        let pkts_f4 = packetize_frame(4, 4000, VideoCodec::H264, false, false, &payload, 1200, 0);
        let (hdr1, _) = VideoPacketHeader::decode(&pkts_f1[0]).unwrap();
        let (hdr2, _) = VideoPacketHeader::decode(&pkts_f2[0]).unwrap();
        let (hdr4, _) = VideoPacketHeader::decode(&pkts_f4[0]).unwrap();

        let mut reassembler = FrameReassembler::default();
        for p in &pkts_f1 {
            let _ = reassembler.push_datagram(p).unwrap();
        }
        // Only send the first shard of frame 2 (incomplete).
        let _ = reassembler.push_datagram(&pkts_f2[0]).unwrap();
        // Frame 3 is completely unseen; frame 4 completes and drops frame 2 + notes unseen frame 3.
        let mut f4_emitted = false;
        for p in &pkts_f4 {
            if reassembler.push_datagram(p).unwrap().is_some() {
                f4_emitted = true;
            }
        }
        assert!(f4_emitted);
        let expected_total =
            hdr1.total_data_shards as u64 + hdr2.total_data_shards as u64 + 1 + hdr4.total_data_shards as u64;
        let expected_lost = (hdr2.total_data_shards as u64 - 1) + 1;
        assert_eq!(reassembler.total_expected_packets, expected_total);
        assert_eq!(reassembler.total_lost_packets, expected_lost);
        assert_eq!(reassembler.total_dropped_frames, 2);
        assert!(reassembler.take_needs_keyframe());
    }
}
