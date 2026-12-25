use anyhow::{anyhow, Result};
use nodex_protocol::VideoCodec;
use openh264::decoder::{Decoder, DecoderConfig};
use openh264::encoder::{
    BitRate, Complexity, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod,
    RateControlMode, UsageType,
};
use openh264::formats::{BgraSliceU8, YUVBuffer, YUVSource};
use openh264::OpenH264API;

use crate::{CapturedFrame, DecodedFrame, EncodedPacket, VideoDecoder, VideoEncoder};

pub struct OpenH264Encoder {
    encoder: Encoder,
    yuv_buf: YUVBuffer,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
}

unsafe impl Send for OpenH264Encoder {}

impl OpenH264Encoder {
    pub fn new(width: u32, height: u32, fps: u32, bitrate_kbps: u32) -> Result<Self> {
        let w = ((width / 2) * 2).max(16);
        let h = ((height / 2) * 2).max(16);
        let encoder = build_encoder(fps, bitrate_kbps)?;
        Ok(Self {
            encoder,
            yuv_buf: YUVBuffer::new(w as usize, h as usize),
            width: w,
            height: h,
            fps: fps.max(1),
            bitrate_kbps: bitrate_kbps.max(200),
        })
    }
}

fn build_encoder(fps: u32, bitrate_kbps: u32) -> Result<Encoder> {
    let bps = bitrate_kbps.max(200).saturating_mul(1000);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4) as u16)
        .unwrap_or(2);
    let cfg = EncoderConfig::new()
        .bitrate(BitRate::from_bps(bps))
        .max_frame_rate(FrameRate::from_hz(fps.max(1) as f32))
        .usage_type(UsageType::ScreenContentRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .complexity(Complexity::Low)
        .num_threads(threads)
        .adaptive_quantization(false)
        .background_detection(false)
        .intra_frame_period(IntraFramePeriod::from_num_frames(fps.max(1) * 2))
        .skip_frames(false)
        .debug(false);
    Encoder::with_api_config(OpenH264API::from_source(), cfg)
        .map_err(|e| anyhow!("init OpenH264 encoder: {e}"))
}

impl VideoEncoder for OpenH264Encoder {
    fn encode(
        &mut self,
        frame: &CapturedFrame,
        force_keyframe: bool,
    ) -> Result<Option<EncodedPacket>> {
        let w = ((frame.width / 2) * 2).max(16) as usize;
        let h = ((frame.height / 2) * 2).max(16) as usize;
        if w as u32 != self.width || h as u32 != self.height {
            self.encoder = build_encoder(self.fps, self.bitrate_kbps)?;
            self.yuv_buf = YUVBuffer::new(w, h);
            self.width = w as u32;
            self.height = h as u32;
        }
        if force_keyframe {
            self.encoder.force_intra_frame();
        }
        let bgra_src = if frame.width as usize == w && frame.height as usize == h {
            BgraSliceU8::new(&frame.bgra, (w, h))
        } else {
            return Ok(None);
        };
        self.yuv_buf.read_bgra8(bgra_src);
        let bitstream = self
            .encoder
            .encode(&self.yuv_buf)
            .map_err(|e| anyhow!("OpenH264 encode failed: {e}"))?;
        let is_keyframe = matches!(bitstream.frame_type(), FrameType::IDR | FrameType::I);
        let data = bitstream.to_vec();
        if data.is_empty() {
            return Ok(None);
        }
        Ok(Some(EncodedPacket {
            codec: VideoCodec::H264,
            is_keyframe,
            pts_us: frame.pts_us,
            data,
        }))
    }

    fn set_bitrate(&mut self, bitrate_kbps: u32) -> Result<()> {
        self.bitrate_kbps = bitrate_kbps.max(200);
        self.encoder = build_encoder(self.fps, self.bitrate_kbps)?;
        Ok(())
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::H264
    }
}

pub struct OpenH264Decoder {
    decoder: Decoder,
}

unsafe impl Send for OpenH264Decoder {}

impl OpenH264Decoder {
    pub fn new() -> Result<Self> {
        let decoder =
            Decoder::with_api_config(OpenH264API::from_source(), DecoderConfig::new().debug(false))
                .map_err(|e| anyhow!("init OpenH264 decoder: {e}"))?;
        Ok(Self { decoder })
    }
}

impl VideoDecoder for OpenH264Decoder {
    fn decode(&mut self, data: &[u8], pts_us: u64) -> Result<Option<DecodedFrame>> {
        let Some(yuv) = self
            .decoder
            .decode(data)
            .map_err(|e| anyhow!("OpenH264 decode failed: {e}"))?
        else {
            return Ok(None);
        };
        let (w, h) = yuv.dimensions();
        let mut bgra = vec![0u8; w * h * 4];
        yuv.write_rgba8(&mut bgra);
        // Convert RGBA -> BGRA in-place (write_rgba8 already sets alpha = 255)
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        Ok(Some(DecodedFrame {
            width: w as u32,
            height: h as u32,
            bgra,
            pts_us,
        }))
    }

    fn codec(&self) -> VideoCodec {
        VideoCodec::H264
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_source::{VirtualInputState, VirtualTestSource};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    #[test]
    fn openh264_roundtrip() {
        let input_state = Arc::new(Mutex::new(VirtualInputState::default()));
        let mut source = VirtualTestSource::new(1280, 720, 60, input_state);
        let mut encoder = OpenH264Encoder::new(1280, 720, 60, 8_000).unwrap();
        let mut decoder = OpenH264Decoder::new().unwrap();

        let mut decoded_count = 0usize;
        let mut total_enc_us = 0u128;
        let mut total_dec_us = 0u128;
        for i in 0..8 {
            let frame = source.render_frame_now();
            let t0 = Instant::now();
            let pkt = encoder.encode(&frame, i == 0).unwrap().expect("packet");
            total_enc_us += t0.elapsed().as_micros();
            let t1 = Instant::now();
            if let Some(dec) = decoder.decode(&pkt.data, pkt.pts_us).unwrap() {
                assert_eq!(dec.width, 1280);
                assert_eq!(dec.height, 720);
                assert_eq!(dec.bgra.len(), 1280 * 720 * 4);
                total_dec_us += t1.elapsed().as_micros();
                decoded_count += 1;
            }
        }
        assert!(decoded_count >= 5, "decoded only {decoded_count}");
        println!(
            "[OpenH264 SW] decoded={decoded_count}/8, avg_enc={:.2}ms, avg_dec={:.2}ms",
            total_enc_us as f64 / 8_000.0,
            total_dec_us as f64 / (decoded_count as f64 * 1000.0)
        );
    }
}
